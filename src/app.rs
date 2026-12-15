//! Giao diện egui — M1 (bảng Requests) + M2 (panel chi tiết + Wire) +
//! M3 (Lượt/Tags/Export) + M4 (SSE LIVE, tray, toast, phím tắt).
//! Mọi HTTP/SSE chạy ở thread nền qua mpsc — UI thread không bao giờ chặn
//! chờ mạng; thread nền tự request_repaint khi có kết quả/sự kiện.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui::{self, Color32, RichText};

use crate::api::{ApiClient, LogQuery};
use crate::badge::{self, BadgeVariant, ChainVariant};
use crate::config::{Config, SelectionMode};
use crate::format;
use crate::models::{
    HealthResponse, LogDiagnosticsResponse, LogFacets, LogListResponse, LogRequestItem,
    LogTurnItem, LogTurnListResponse, RequestLoggedEvent, TurnRequestsResponse,
};
use crate::sse::{ConnState, SseEvent, SseMsg};
use crate::toast::{ToastAction, ToastGrouper};
use crate::tray::{TrayAction, TrayHandle};
use crate::wire;

pub enum Msg {
    Health(Result<HealthResponse, String>),
    Logs { tab: u64, generation: u64, clients: Vec<String>, result: Result<LogListResponse, String> },
    Facets { tab: u64, generation: u64, result: Result<LogFacets, String> },
    Turns { tab: u64, generation: u64, clients: Vec<String>, result: Result<LogTurnListResponse, String> },
    TurnChildren {
        tab: u64,
        key: String,
        offset: i64,
        result: Result<TurnRequestsResponse, String>,
    },
    Detail {
        tab: u64,
        id: String,
        result: Result<(LogRequestItem, String), String>,
    },
    Diagnostics {
        tab: u64,
        id: String,
        result: Result<LogDiagnosticsResponse, String>,
    },
    Clients(Vec<(String, String)>),
    TagsList(Vec<String>),
    TagOp {
        id: String,
        result: Result<(), String>,
    },
    Export {
        tab: u64,
        format: String,
        result: Result<Vec<u8>, String>,
    },
    Sse(SseMsg),
    /// v0.1.16: kết quả kiểm tra cập nhật từ GitHub Releases.
    UpdateCheck(Result<Option<crate::update::ReleaseInfo>, String>),
    UpdateProgress(u8),
    UpdateDownloaded(Result<std::path::PathBuf, String>),
    Translated {
        key: String,
        result: Result<String, String>,
    },
}

/// Trạng thái dịch một thông báo lỗi (v0.1.20), khoá theo nội dung gốc.
#[derive(Clone, Debug, PartialEq)]
enum TranslationState {
    Pending,
    Done(String),
    Failed(String),
}

/// Trạng thái nút Cập nhật trên topbar (v0.1.16).
#[derive(Clone, PartialEq)]
enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available(crate::update::ReleaseInfo),
    Downloading(u8),
    Failed(String),
}

const OUTCOMES: [(&str, &str); 5] = [
    ("Tất cả", ""),
    ("Thành công", "200"),
    ("Đã cứu", "recovered"),
    ("Lỗi cuối", "final_error"),
    ("Cổng chặn", "gate_blocked_only"),
];

const ERROR_CLASSES: [&str; 8] = [
    "",
    "5xx",
    "4xx",
    "429",
    "timeout",
    "stream_error",
    "ssrf_blocked",
    "client_disconnected",
];

/// Preset khoảng thời gian — nhãn + thứ tự đúng Web UI (segmented
/// 1H · 24H · 7N · 30N · 60N · Tất cả; mặc định "1h").
const SINCE_PRESETS: [(&str, &str, i64); 6] = [
    ("1H", "1h", 3600),
    ("24H", "24h", 86_400),
    ("7N", "7d", 7 * 86_400),
    ("30N", "30d", 30 * 86_400),
    ("60N", "60d", 60 * 86_400),
    ("Tất cả", "", 0),
];

/// Cờ triage miền (đợt v0.1.2): (nhãn, khóa state, khóa counters trong facets).
/// Param API tương ứng nằm ở api::LogQuery (has_failover=1, ...).
const TRIAGE_CHIPS: [(&str, &str); 7] = [
    ("Có Failover", "has_failover"),
    ("Có Drift", "has_drift"),
    ("Có Cảnh báo", "has_warnings"),
    ("Hết lượt", "has_turn_limit"),
    ("RC11 Cứu", "has_rc11_recovery"),
    ("Dịch giao thức", "protocol_bridged"),
    ("Ẩn 499", "exclude_disconnected"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum ViewMode {
    Requests,
    Turns,
}

struct RequestSelection {
    index: Option<usize>,
    id: Option<String>,
    reload_panel: bool,
}

/// Giữ khóa của chế độ đang dùng khi hàng không có trên trang này.
/// Vị trí vượt trang không khớp hàng nào trong vòng vẽ của render_table.
fn resolve_selection(
    mode: SelectionMode,
    items: &[LogRequestItem],
    index: Option<usize>,
    id: Option<&str>,
    panel_id: Option<&str>,
) -> RequestSelection {
    match mode {
        SelectionMode::StickyRow => RequestSelection {
            index: id.and_then(|key| items.iter().position(|row| row.request_id == key)),
            id: id.map(str::to_owned),
            reload_panel: false,
        },
        SelectionMode::FixedPos => {
            let row = index.and_then(|i| items.get(i));
            RequestSelection {
                index,
                id: row.map(|row| row.request_id.clone()),
                reload_panel: row.zip(panel_id).is_some_and(|(row, old)| row.request_id != old),
            }
        }
    }
}

#[cfg(test)]
mod selection_tests {
    use super::{resolve_selection, Config, LogRequestItem, SelectionMode::*};

    fn rows(ids: &[&str]) -> Vec<LogRequestItem> {
        ids.iter()
            .map(|id| LogRequestItem {
                request_id: id.to_string(),
                ..Default::default()
            })
            .collect()
    }

    #[test]
    fn sticky_follows_inserted_rows() {
        let items = rows(&["new", "a", "b"]);
        let s = resolve_selection(StickyRow, &items, Some(1), Some("b"), Some("b"));
        assert_eq!(s.index, Some(2));
        assert_eq!(s.id.as_deref(), Some("b"));
        assert!(!s.reload_panel);
    }

    #[test]
    fn sticky_hides_then_returns_on_another_page() {
        let s = resolve_selection(StickyRow, &rows(&["new", "a"]), Some(1), Some("b"), None);
        assert_eq!(s.index, None);
        assert_eq!(s.id.as_deref(), Some("b"));
        let s = resolve_selection(StickyRow, &rows(&["b", "c"]), s.index, s.id.as_deref(), None);
        assert_eq!(s.index, Some(0));
        assert!(!s.reload_panel);
    }

    #[test]
    fn fixed_retargets_open_panel_only_when_id_changes() {
        let items = rows(&["new", "a", "b"]);
        let s = resolve_selection(FixedPos, &items, Some(1), Some("b"), Some("b"));
        assert_eq!(s.index, Some(1));
        assert_eq!(s.id.as_deref(), Some("a"));
        assert!(s.reload_panel);
        assert!(!resolve_selection(FixedPos, &items, Some(1), Some("a"), Some("a")).reload_panel);
        assert!(!resolve_selection(FixedPos, &items, Some(1), Some("b"), None).reload_panel);
    }

    #[test]
    fn fixed_hides_on_short_page_without_clamping() {
        let short = rows(&["c"]);
        let s = resolve_selection(FixedPos, &short, Some(1), Some("b"), Some("b"));
        assert!(s.index.and_then(|i| short.get(i)).is_none());
        assert_eq!(s.id, None);
        assert!(!s.reload_panel);
        let s = resolve_selection(FixedPos, &rows(&["d", "e"]), s.index, None, Some("b"));
        assert_eq!(s.index, Some(1));
        assert_eq!(s.id.as_deref(), Some("e"));
        assert!(s.reload_panel);
    }

    #[test]
    fn selection_mode_defaults_and_round_trips() {
        let mut cfg: Config = serde_json::from_str("{}").unwrap();
        assert_eq!(cfg.selection_mode, StickyRow);
        assert_eq!(serde_json::to_value(&cfg).unwrap()["selection_mode"], "sticky_row");
        cfg.selection_mode = FixedPos;
        let json = serde_json::to_value(&cfg).unwrap();
        assert_eq!(json["selection_mode"], "fixed_pos");
        assert_eq!(serde_json::from_value::<Config>(json).unwrap().selection_mode, FixedPos);
    }
}

#[cfg(test)]
mod client_tests {
    use super::Tab;
    use crate::config::TabCfg;

    #[test]
    fn migrate_single_and_round_trip_many() {
        let old: TabCfg = serde_json::from_str(r#"{"client_id":"a"}"#).unwrap();
        assert_eq!(old.client_ids, ["a"]);
        let empty: TabCfg = serde_json::from_str(r#"{"client_id":""}"#).unwrap();
        assert!(empty.client_ids.is_empty());
        let cfg: TabCfg = serde_json::from_str(r#"{"client_ids":["a","b","a",""]}"#).unwrap();
        let tab = Tab::from_cfg(1, &cfg);
        let saved = serde_json::to_value(tab.to_cfg()).unwrap();
        assert_eq!(saved["client_ids"], serde_json::json!(["a", "b"]));
        assert!(saved.get("client_id").is_none());
    }

    #[test]
    fn tab_name_uses_two_labels_and_remainder() {
        let mut tab = Tab::blank(1);
        tab.client_ids = vec!["a".into(), "b".into(), "c".into()];
        let name = tab.display_name(&[("a".into(), "Alpha".into()), ("b".into(), "Beta".into())]);
        assert!(name.contains("Alpha, Beta (+1)"));
    }

    #[test]
    fn background_badge_matches_any_selected_or_all() {
        let mut tab = Tab::blank(1);
        assert!(tab.matches_client("other"));
        tab.client_ids = vec!["a".into(), "b".into()];
        assert!(tab.matches_client("b"));
        assert!(!tab.matches_client("other"));
    }
}

#[cfg(test)]
mod tab_live_tests {
    use super::{
        auto_load_decision, load_decision, Duration, GateDecision, Instant, LoadKind,
        LiveAction, LogRequestItem, LogTurnItem, ReconnectSignal, ReconnectTracker,
        RequestLoggedEvent, Tab, ViewMode, MAX_CONCURRENT_LOADS,
    };

    fn event(outcome: &str, client: &str) -> RequestLoggedEvent {
        RequestLoggedEvent {
            outcome_category: outcome.into(),
            client_id: client.into(),
            status_code: 502,
            ..Default::default()
        }
    }

    #[test]
    fn background_matches_outcome_and_any_selected_client() {
        let mut tab = Tab::blank(1);
        tab.client_ids = vec!["a".into(), "b".into()];
        tab.outcome = "final_error".into();
        tab.record_background(&event("success", "b"), true, false);
        tab.record_background(&event("final_error", "c"), true, false);
        assert!(!tab.dirty);
        assert_eq!(tab.unseen_errors, 0);
        tab.record_background(&event("final_error", "b"), true, false);
        assert!(tab.dirty);
        assert_eq!(tab.unseen_errors, 1);
    }

    #[test]
    fn aliases_and_uncertain_events_are_not_lost() {
        let mut tab = Tab::blank(1);
        tab.outcome = "gate_blocked_only".into();
        assert!(tab.may_match(&event("gate_blocked_all", "a")));
        assert!(!tab.may_match(&event("success", "a")));
        tab.outcome = "200".into();
        assert!(tab.may_match(&event("success", "a")));
        assert!(!tab.may_match(&event("final_error", "a")));
        tab.client_ids = vec!["b".into()];
        assert!(tab.may_match(&RequestLoggedEvent::default()));
        assert!(tab.may_match(&event("unknown", "b")));
    }

    #[test]
    fn activate_dirty_reloads_without_resetting_tab() {
        let mut tab = Tab::blank(2);
        tab.loaded_once = true;
        tab.q = "test".into();
        tab.page = 3;
        tab.expanded_turn = Some("turn".into());
        tab.record_background(&event("final_error", "b"), true, false);
        assert!(tab.activate(true));
        tab.begin_load();
        assert!(!tab.dirty && tab.loading);
        assert_eq!(tab.unseen_errors, 0);
        assert_eq!(tab.query(50).page, 3);
        assert_eq!(tab.query(50).q, "test");
        assert_eq!(tab.expanded_turn.as_deref(), Some("turn"));
        tab.finish_load(false);
        assert!(!tab.activate(true));
    }

    #[test]
    fn disabled_or_paused_defers_existing_dirty_without_marking_more() {
        let mut tab = Tab::blank(2);
        tab.loaded_once = true;
        let item = event("success", "a");
        tab.record_background(&item, false, false);
        tab.record_background(&item, true, true);
        assert!(!tab.dirty);
        tab.record_background(&item, true, false);
        assert!(!tab.activate(false));
        assert!(tab.dirty && tab.activate(true));
    }

    #[test]
    fn active_live_preserves_pill_rules() {
        let mut tab = Tab::blank(1);
        let item = event("success", "a");
        assert_eq!(tab.live_action(&item, true, false, false), LiveAction::Ignore);
        assert_eq!(tab.live_action(&item, true, true, true), LiveAction::Pill);
        assert_eq!(tab.live_action(&item, true, true, false), LiveAction::Reload);
        tab.page = 2;
        assert_eq!(tab.live_action(&item, true, true, false), LiveAction::Pill);
        tab.page = 1;
        tab.q = "query".into();
        assert_eq!(tab.live_action(&item, true, true, false), LiveAction::Pill);
    }

    #[test]
    fn burst_keeps_current_load_and_requests_one_follow_up() {
        let mut tab = Tab::blank(1);
        tab.begin_load();
        let item = event("success", "a");
        for _ in 0..5 {
            let action = tab.live_action(&item, true, true, false);
            assert_eq!(action, LiveAction::MarkDirty);
            tab.dirty |= action == LiveAction::MarkDirty;
        }
        assert!(tab.finish_load(false));
        tab.begin_load();
        assert_eq!(tab.load_generation, 2);
        assert!(!tab.finish_load(true));
        assert!(tab.dirty); // lỗi giữ cờ nhưng không tự tạo vòng lặp
    }

    #[test]
    fn background_throttles_and_keeps_events_during_load_and_on_error() {
        let mut tab = Tab::blank(2);
        let now = Instant::now();
        tab.record_background(&event("final_error", "a"), true, false);
        assert!(tab.background_due(now));
        tab.begin_load();
        tab.last_background = Some(now);
        tab.record_background(&event("success", "a"), true, false);
        assert!(!tab.background_due(now + Duration::from_secs(11)));
        tab.finish_load(false);
        assert_eq!(tab.unseen_errors, 1);
        assert!(!tab.background_due(now + Duration::from_secs(9)));
        assert!(tab.background_due(now + Duration::from_secs(10)));
        tab.begin_load();
        tab.finish_load(true);
        assert!(tab.dirty);
    }

    #[test]
    fn auto_burst_100_events_in_one_second_starts_one_load() {
        let mut tab = Tab::blank(1);
        let t0 = Instant::now();
        let mut starts = 0;
        for i in 0..100 {
            tab.note_auto_event();
            let now = t0 + Duration::from_millis(i * 10);
            if tab.take_auto_load(now) {
                starts += 1;
                tab.begin_load();
                tab.finish_load(false);
            }
        }
        assert_eq!(starts, 1);
        assert!(tab.auto_pending);
        assert!(!tab.take_auto_load(t0 + Duration::from_secs(1)));
        assert!(tab.take_auto_load(t0 + Duration::from_secs(2)));
    }

    #[test]
    fn auto_load_never_overlaps_and_follows_up_after_interval() {
        let mut tab = Tab::blank(1);
        let t0 = Instant::now();
        tab.note_auto_event();
        assert!(tab.take_auto_load(t0));
        tab.begin_load();
        tab.note_auto_event();
        // Đang tải dở: dù đã qua lâu hơn khoảng giãn cũng không chồng.
        assert!(!tab.take_auto_load(t0 + Duration::from_secs(10)));
        tab.finish_load(false);
        assert!(tab.take_auto_load(t0 + Duration::from_secs(10)));
        assert!(!tab.auto_pending);
    }

    #[test]
    fn manual_load_is_immediate_and_health_only_follows_manual() {
        let t0 = Instant::now();
        // Trong khoảng giãn và đang tải dở, tự động phải chờ nhưng tay tải ngay.
        assert_eq!(
            load_decision(LoadKind::Auto, t0 + Duration::from_secs(1), true, true, Some(t0)),
            GateDecision::Wait
        );
        assert_eq!(
            load_decision(LoadKind::Manual, t0 + Duration::from_secs(1), true, true, Some(t0)),
            GateDecision::LoadNow
        );
        assert!(LoadKind::Manual.include_health(false));
        assert!(!LoadKind::Manual.include_health(true));
        assert!(!LoadKind::Auto.include_health(false));
        assert!(!LoadKind::Background.include_health(false));
        assert_eq!(MAX_CONCURRENT_LOADS, 2);
        assert_eq!(
            auto_load_decision(t0 + Duration::from_secs(2), false, true, Some(t0)),
            GateDecision::LoadNow
        );
        assert_eq!(
            auto_load_decision(t0 + Duration::from_secs(1), false, true, Some(t0)),
            GateDecision::Wait
        );
    }

    #[test]
    fn dirty_only_follow_up_is_not_lost_and_respects_2s_gate() {
        // throttle-b: dirty đặt TRỰC TIẾP (không qua note_auto_event, như
        // đường tab nền dirty -> kích hoạt tải / dirty cũ) trong lúc đang
        // tải phải sinh tải bù qua cổng, không bị finish_lab_bỏ rơi.
        let mut tab = Tab::blank(1);
        let t0 = Instant::now();
        tab.note_auto_event();
        assert!(tab.take_auto_load(t0));
        tab.begin_load();
        tab.dirty = true; // dirty-only: cố ý KHÔNG note_auto_event
        assert!(tab.finish_load(false), "dirty tích lũy trong lúc tải");
        tab.merge_dirty_follow_up(true, false);
        assert!(tab.auto_pending, "dirty-only phải hợp nhất thành auto_pending");
        // Chưa qua 2 giây: cổng giữ, không chồng/không tải ngay.
        assert!(!tab.take_auto_load(t0 + Duration::from_millis(500)));
        assert!(tab.auto_pending);
        // Qua khoảng giãn: tải bù được phép đúng một lần rồi hết dấu.
        assert!(tab.take_auto_load(t0 + Duration::from_secs(2)));
        assert!(!tab.auto_pending);
        assert!(!tab.take_auto_load(t0 + Duration::from_secs(3)));
    }

    #[test]
    fn dirty_only_burst_stays_within_one_per_2s_and_manual_is_immediate() {
        // Bão 100 sự kiện dirty-only tới trong lúc tải đầu: sau khi xong
        // chỉ còn đúng một tải bù hợp lệ, và chỉ sau mốc 2 giây.
        let mut tab = Tab::blank(1);
        let t0 = Instant::now();
        tab.note_auto_event();
        assert!(tab.take_auto_load(t0));
        tab.begin_load();
        for _ in 0..100 {
            tab.dirty = true;
        }
        let pending = tab.finish_load(false);
        tab.merge_dirty_follow_up(pending, false);
        let mut starts = 0;
        for ms in [500u64, 1000, 1500, 1999] {
            if tab.take_auto_load(t0 + Duration::from_millis(ms)) {
                starts += 1;
            }
        }
        assert_eq!(starts, 0, "không tải bù thứ hai trong cửa sổ 2 giây");
        assert!(tab.take_auto_load(t0 + Duration::from_secs(2)));
        tab.begin_load();
        assert!(!tab.finish_load(false));
        assert!(!tab.take_auto_load(t0 + Duration::from_secs(10)));
        // Thao tác tay vẫn tải ngay kể cả trong khoảng giãn/đang tải dở.
        assert_eq!(
            load_decision(LoadKind::Manual, t0 + Duration::from_secs(1), true, true, Some(t0)),
            GateDecision::LoadNow
        );
    }

    #[test]
    fn failed_load_keeps_dirty_without_follow_up_loop() {
        // Đường lỗi cũ giữ nguyên: dirty của lần tải lỗi không tự hợp nhất
        // thành tải bù (tránh vòng lặp tải hỏng khi thiếu SSE mới).
        let mut tab = Tab::blank(1);
        let t0 = Instant::now();
        tab.note_auto_event();
        assert!(tab.take_auto_load(t0));
        tab.begin_load();
        tab.dirty = true;
        let pending = tab.finish_load(true);
        tab.merge_dirty_follow_up(pending, true);
        assert!(!tab.auto_pending);
        assert!(tab.dirty, "lỗi giữ dirty cho các đường khác (nền/kích hoạt)");
        assert!(!tab.take_auto_load(t0 + Duration::from_secs(10)));
    }

    // ---- sseins-a: chèn dòng từ payload SSE, không gọi API ----

    fn full_event(id: &str) -> RequestLoggedEvent {
        fn full_event_inner(id: &str) -> RequestLoggedEvent {
            RequestLoggedEvent {
                request_id: id.to_string(),
                session_id: "sess-1".into(),
                turn_id: "turn-1".into(),
                client_id: "claude-code".into(),
                client_label: "Claude Code".into(),
                leg_id: "A-1".into(),
                model_id: "claude-sonnet-4-5".into(),
                request_type: "TEXT_TOOL".into(),
                src_proto: Some("anthropic".into()),
                protocol: Some("openai".into()),
                timestamp: Some(1_735_689_600.0),
                outcome_category: "success".into(),
                status_code: 200,
                path_summary: "A-1 -> B-1".into(),
                input_tokens: Some(48_200),
                output_tokens: Some(1_200),
                cached_tokens: Some(36_200),
                total_tokens: Some(49_400),
                cost_vnd: Some(12_500.0),
                latency_ms: Some(1_234.0),
                warning_count: Some(0),
                drift_count: Some(0),
                ..Default::default()
            }
        }
        full_event_inner(id)
    }

    fn seed_tab(tab: &mut Tab, page_size: usize) {
        tab.loaded_once = true;
        tab.page = 1;
        tab.total = page_size as i64;
        tab.items = (0..page_size)
            .map(|i| LogRequestItem {
                request_id: format!("old-{i}"),
                timestamp: 1_735_689_000.0 - i as f64,
                ..Default::default()
            })
            .collect();
        tab.seen_page_ids = tab.items.iter().map(|r| r.request_id.clone()).collect();
    }

    #[test]
    fn sseins_full_payload_inserts_at_head_truncates_and_bumps_total() {
        let mut tab = Tab::blank(1);
        seed_tab(&mut tab, 3);
        let ev = full_event("req-new");
        assert_eq!(tab.live_action(&ev, true, true, false), LiveAction::Insert);
        assert!(tab.try_insert_live(&ev, 3));
        assert_eq!(tab.items.len(), 3, "cắt đuôi theo page_size");
        assert_eq!(tab.items[0].request_id, "req-new");
        assert_eq!(tab.items[0].input_tokens, 48_200);
        assert_eq!(tab.items[0].path_summary, "A-1 -> B-1");
        assert_eq!(tab.total, 4, "total +1");
        assert!(tab.seen_page_ids.contains("req-new"));
    }

    #[test]
    fn sseins_duplicate_request_id_never_inserts_twice() {
        let mut tab = Tab::blank(1);
        seed_tab(&mut tab, 3);
        let ev = full_event("old-0"); // đã có trong trang
        assert!(ev.is_full_row_payload());
        assert!(!tab.try_insert_live(&ev, 3));
        assert_eq!(tab.total, 3);
        // Chèn một lần rồi bắn lại cùng sự kiện: lần hai là trùng.
        let ev2 = full_event("req-new");
        assert!(tab.try_insert_live(&ev2, 3));
        assert!(!tab.try_insert_live(&ev2, 3));
        assert_eq!(tab.total, 4);
        assert_eq!(tab.items.iter().filter(|r| r.request_id == "req-new").count(), 1);
    }

    #[test]
    fn sseins_missing_payload_fields_fall_back_to_throttle_reload() {
        let mut tab = Tab::blank(1);
        seed_tab(&mut tab, 3);
        // Daemon cũ: không timestamp/tokens -> Reload qua cổng 2s, không chèn.
        let old = event("success", "claude-code");
        assert_eq!(tab.live_action(&old, true, true, false), LiveAction::Reload);
        assert!(!tab.try_insert_live(&old, 3));
        assert_eq!(tab.total, 3);
        // Thiếu một trường vẽ dòng (timestamp) cũng fallback.
        let mut no_ts = full_event("req-x");
        no_ts.timestamp = None;
        assert_eq!(tab.live_action(&no_ts, true, true, false), LiveAction::Reload);
        assert!(!tab.try_insert_live(&no_ts, 3));
        // Thiếu tokens cũng fallback.
        let mut no_tok = full_event("req-y");
        no_tok.input_tokens = None;
        no_tok.output_tokens = None;
        no_tok.cached_tokens = None;
        no_tok.total_tokens = None;
        assert_eq!(tab.live_action(&no_tok, true, true, false), LiveAction::Reload);
    }

    #[test]
    fn sseins_filter_matching_gates_insert_but_keeps_pill_rules() {
        let mut tab = Tab::blank(1);
        seed_tab(&mut tab, 3);
        // outcome không khớp tab lọc -> không chèn (Reload qua throttle);
        // pill rules cũ không đổi qua đường Insert.
        tab.outcome = "final_error".into();
        let ev = full_event("req-new"); // success
        assert!(!tab.matches_filter_for_insert(&ev, &ev.to_row().unwrap()));
        assert_eq!(tab.live_action(&ev, true, true, false), LiveAction::Reload);
        // client ngoài tập đã chọn -> không chèn.
        tab.outcome.clear();
        tab.client_ids = vec!["other".into()];
        assert!(!tab.try_insert_live(&ev, 3));
        tab.client_ids.clear();
        // leg không khớp cả leg_id lẫn path -> không chèn.
        tab.leg_id = "Z-9".into();
        assert!(!tab.try_insert_live(&ev, 3));
        // leg khớp qua path_summary (B-1) -> chèn được.
        tab.leg_id = "B-1".into();
        assert!(tab.try_insert_live(&ev, 3));
        // q có chữ -> không suy được từ payload -> không chèn; pill như cũ.
        let mut tab2 = Tab::blank(1);
        seed_tab(&mut tab2, 3);
        tab2.q = "xyz".into();
        let ev2 = full_event("req-q");
        assert_eq!(tab2.live_action(&ev2, true, true, false), LiveAction::Pill);
        assert!(!tab2.try_insert_live(&ev2, 3));
        // trang > 1 -> pill như cũ, không chèn.
        let mut tab3 = Tab::blank(1);
        seed_tab(&mut tab3, 3);
        tab3.page = 2;
        assert_eq!(tab3.live_action(&ev2, true, true, false), LiveAction::Pill);
        // LIVE tắt / tạm dừng -> Ignore/Pill như cũ, không chèn.
        let mut tab4 = Tab::blank(1);
        seed_tab(&mut tab4, 3);
        assert_eq!(tab4.live_action(&ev2, true, false, false), LiveAction::Ignore);
        assert_eq!(tab4.live_action(&ev2, true, true, true), LiveAction::Pill);
    }

    #[test]
    fn sseins_background_tab_inserts_only_after_page1_loaded_and_counts_badge() {
        let ev = full_event("req-bg");
        let mut err = ev.clone();
        err.outcome_category = "final_error".into();
        err.status_code = 502;
        err.final_error_class = Some("5xx".into());
        // Chưa load trang 1 -> không chèn, semantics cũ (dirty + badge).
        let mut fresh = Tab::blank(2);
        assert!(!fresh.try_insert_live_background(&err, 50));
        fresh.record_background(&err, true, false);
        assert!(fresh.dirty);
        assert_eq!(fresh.unseen_errors, 1);
        // Đã load trang 1 + khớp -> chèn, badge vẫn đếm, dirty không tự đặt.
        let mut loaded = Tab::blank(2);
        seed_tab(&mut loaded, 3);
        assert!(loaded.try_insert_live_background(&err, 3));
        assert_eq!(loaded.items[0].request_id, "req-bg");
        assert_eq!(loaded.total, 4);
        loaded.count_unseen_error(&err); // đúng đường handle_sse đi khi đã chèn
        assert_eq!(loaded.unseen_errors, 1);
        assert!(!loaded.dirty, "đã chèn tươi thì không đánh dirty thêm");
        // Không khớp (client ngoài tập) -> không chèn, về đường cũ.
        let mut filtered = Tab::blank(2);
        seed_tab(&mut filtered, 3);
        filtered.client_ids = vec!["other".into()];
        assert!(!filtered.try_insert_live_background(&err, 3));
    }

    #[test]
    fn sseins_insert_preserves_selected_id_both_modes() {
        let mut tab = Tab::blank(1);
        seed_tab(&mut tab, 3);
        tab.selected = Some(1);
        tab.selected_id = Some("old-1".into());
        let ev = full_event("req-new");
        assert!(tab.try_insert_live(&ev, 3));
        // try_insert_live không đụng selection: StickyRow tự theo id ở
        // vòng vẽ (resolve_selection), FixedPos giữ nguyên số vị trí.
        assert_eq!(tab.selected, Some(1));
        assert_eq!(tab.selected_id.as_deref(), Some("old-1"));
        assert_eq!(tab.items[2].request_id, "old-1", "hàng chọn dời xuống 1 ô cùng trang");
    }

    #[test]
    fn sseins_reconnect_tracker_fires_once_per_loss() {
        let mut t = ReconnectTracker::new();
        // Nối đầu: không đối chiếu.
        assert_eq!(t.note_live(), ReconnectSignal::None);
        // Byte/event tiếp theo khi đang Live: không lặp.
        assert_eq!(t.note_live(), ReconnectSignal::None);
        // Mất kết nối rồi nối lại: đúng một lần.
        t.note_down();
        assert_eq!(t.note_live(), ReconnectSignal::ReconnectedAfterLoss);
        assert_eq!(t.note_live(), ReconnectSignal::None);
        // Mất lần nữa (nhiều State Lost/Reconnecting liên tiếp chỉ tính
        // một đợt): Down -> Down không tạo tín hiệu thừa.
        t.note_down();
        t.note_down();
        assert_eq!(t.note_live(), ReconnectSignal::ReconnectedAfterLoss);
        // Mất kết nối TRƯỚC lần sống đầu không sinh đối chiếu.
        let mut t2 = ReconnectTracker::new();
        t2.note_down();
        assert_eq!(t2.note_live(), ReconnectSignal::None);
    }

    #[test]
    fn sseinsb_clean_burst_after_load_inserts_without_followup_load() {
        // sseins-b (do tach nguon tren GUI that): sau khi tai dau xong va
        // dang o trang 1 khong loc, burst bundle du truong chi chen tai
        // cho - khong dat dirty/auto_pending nen khong sinh tai bu
        // (requests+facets) nao. Coi chung voi day dirty duoc khoa o
        // burst_keeps_current_load_and_requests_one_follow_up.
        let mut tab = Tab::blank(1);
        seed_tab(&mut tab, 5);
        tab.loaded_once = true;
        assert!(!tab.loading);
        for i in 0..20 {
            let ev = full_event(&format!("req-sseinsb-clean-{i}"));
            assert_eq!(tab.live_action(&ev, true, true, false), LiveAction::Insert);
            assert!(tab.try_insert_live(&ev, 50));
        }
        assert_eq!(tab.items.len(), 25);
        assert_eq!(tab.total, 25);
        assert!(!tab.dirty, "burst sach khong duoc dat dirty");
        assert!(!tab.auto_pending, "burst sach khong duoc danh dau tai tu dong");
        assert!(!tab.take_auto_load(Instant::now() + Duration::from_secs(10)));
    }

    #[test]
    fn sseins_error_class_cache_and_triage_gates() {
        let mut tab = Tab::blank(1);
        seed_tab(&mut tab, 3);
        let ev = full_event("req-new");
        // Lớp lỗi: tab lọc 5xx, payload success không có lớp lỗi -> chặn.
        tab.error_class = "5xx".into();
        assert!(!tab.try_insert_live(&ev, 3));
        tab.error_class.clear();
        // Cache hit: payload có cached > 0 -> qua; miss thì chặn.
        tab.cache_status = "miss".into();
        assert!(!tab.try_insert_live(&ev, 3));
        tab.cache_status = "hit".into();
        assert!(tab.try_insert_live(&ev, 3));
        // Triage has_turn_limit: payload không có trường này -> chặn.
        let mut tab2 = Tab::blank(1);
        seed_tab(&mut tab2, 3);
        tab2.triage[3] = true;
        assert!(!tab2.try_insert_live(&full_event("req-z"), 3));
        // Tag filter: payload không có tag khớp -> chặn.
        let mut tab3 = Tab::blank(1);
        seed_tab(&mut tab3, 3);
        tab3.tag_filter = "can-xem".into();
        assert!(!tab3.try_insert_live(&full_event("req-z"), 3));
    }

    fn bundle_request_row(id: &str) -> LogRequestItem {
        LogRequestItem {
            request_id: id.to_string(),
            session_id: "sess-1".into(),
            turn_id: "turn-1".into(),
            timestamp: 1_735_689_600.0,
            client_id: "claude-code".into(),
            client_label: "Claude Code".into(),
            request_type: "TEXT_TOOL".into(),
            model_id: "claude-sonnet-4-5".into(),
            src_proto: Some("anthropic".into()),
            protocol: Some("openai".into()),
            leg_id: "A-1".into(),
            path_summary: "A-1 -> B-1".into(),
            outcome_category: "success".into(),
            status_code: 200,
            latency_ms: 1234.0,
            input_tokens: 48_200,
            cached_tokens: 36_200,
            output_tokens: 1_200,
            total_tokens: 49_400,
            cost_vnd: 12_500.0,
            cache_pct: Some(75.0),
            cache_write_tokens: 10,
            reasoning_tokens: 5,
            ..Default::default()
        }
    }

    fn bundle_prompt_row() -> LogTurnItem {
        LogTurnItem {
            session_id: "sess-1".into(),
            turn_id: "turn-1".into(),
            started_at: 1_735_689_600.0,
            client_id: "claude-code".into(),
            client_label: "Claude Code".into(),
            request_count: 3,
            request_types: vec!["TEXT_TOOL".into()],
            src_proto: Some("anthropic".into()),
            protocol: Some("openai".into()),
            input_tokens: 90_000,
            cached_tokens: 50_000,
            output_tokens: 3_000,
            total_tokens: Some(93_000),
            latency_ms: Some(5_200.0),
            cost_vnd: 8_400.0,
            cache_pct: Some(55.0),
            turn_status: "ok".into(),
            warning_count: Some(0),
            drift_count: Some(0),
            ..Default::default()
        }
    }

    #[test]
    fn sseins_bundle_request_inserts_into_requests_tab() {
        let mut tab = Tab::blank(1);
        seed_tab(&mut tab, 3);
        let mut ev = full_event("req-bundle");
        ev.input_tokens = Some(1); // phang lech: bundle phai thang
        ev.request = Some(bundle_request_row("req-bundle"));
        ev.prompt = Some(bundle_prompt_row());
        assert!(ev.has_bundle());
        assert_eq!(tab.live_action(&ev, true, true, false), LiveAction::Insert);
        assert!(tab.try_insert_live(&ev, 3));
        assert_eq!(tab.items[0].input_tokens, 48_200, "tokens lay tu bundle request");
        assert_eq!(tab.items[0].cache_pct, Some(75.0));
        assert_eq!(tab.items[0].path_summary, "A-1 -> B-1");
        assert_eq!(tab.total, 4);
        assert!(!tab.try_insert_live(&ev, 3), "chong trung theo request_id");
    }

    #[test]
    fn sseins_bundle_prompt_inserts_into_turns_tab() {
        let mut tab = Tab::blank(1);
        tab.mode = ViewMode::Turns;
        tab.loaded_once = true;
        tab.turns = vec![LogTurnItem {
            session_id: "sess-old".into(),
            turn_id: "turn-old".into(),
            ..Default::default()
        }];
        tab.turns_total = 1;
        let ev = RequestLoggedEvent {
            request_id: "req-prompt".into(),
            session_id: "sess-1".into(),
            turn_id: "turn-1".into(),
            client_id: "claude-code".into(),
            outcome_category: "success".into(),
            status_code: 200,
            prompt: Some(bundle_prompt_row()),
            ..Default::default()
        };
        assert_eq!(tab.live_action(&ev, true, true, false), LiveAction::Insert);
        assert!(tab.try_insert_live_turn(&ev, 50));
        assert_eq!(tab.turns[0].session_id, "sess-1");
        assert_eq!(tab.turns[0].request_count, 3);
        assert_eq!(tab.turns_total, 2);
        assert!(!tab.try_insert_live_turn(&ev, 50), "chong trung theo (session, turn)");
        let mut req_tab = Tab::blank(1);
        seed_tab(&mut req_tab, 3);
        assert!(ev.to_row().is_none());
        assert!(!req_tab.try_insert_live(&ev, 3));
    }

    #[test]
    fn sseins_bundle_turns_filter_mismatch_and_prompt_only_fallback() {
        let mut tab = Tab::blank(1);
        tab.mode = ViewMode::Turns;
        tab.loaded_once = true;
        tab.outcome = "final_error".into();
        let ev = RequestLoggedEvent {
            prompt: Some(bundle_prompt_row()),
            ..Default::default()
        };
        assert!(!tab.try_insert_live_turn(&ev, 50));
        assert_eq!(tab.live_action(&ev, true, true, false), LiveAction::Reload);
        let mut req_tab = Tab::blank(1);
        seed_tab(&mut req_tab, 3);
        assert_eq!(req_tab.live_action(&ev, true, true, false), LiveAction::Reload);
    }
}

struct TurnChildren {
    items: Vec<LogRequestItem>,
    total: i64,
    loading: bool,
    error: Option<String>,
}

struct DetailPanel {
    id: String,
    detail: Option<LogRequestItem>,
    raw_json: String,
    diag: Option<LogDiagnosticsResponse>,
    diag_failed: bool,
    diag_loading: bool,
    tag_input: String,
    tag_error: Option<String>,
}

struct ToastCard {
    id: u64,
    title: String,
    body: String,
    request_id: Option<String>,
    /// v0.1.13: mốc tạo — toast tự hết hạn sau 10s như toast thật.
    created: Instant,
}

/// Một tab log (v0.1.22): chế độ + bộ lọc + dữ liệu + panel chi tiết
/// riêng. NhLogsApp Deref/DerefMut tới tab đang mở nên toàn bộ code
/// render/handler cũ (self.q, self.items, self.panel…) không đổi;
/// kết quả thread nền mang uid tab và được áp vào đúng tab đó.
pub struct Tab {
    uid: u64,
    /// Tên chủ tự đặt (bấm đúp); rỗng = tự sinh từ bộ lọc.
    custom_name: String,
    /// Panel chi tiết cần khôi phục sau khi tab tải xong (state bền).
    restore_panel_id: String,
    /// Lượt cần mở rộng lại sau khi tab Lượt tải xong.
    restore_expanded: Option<(String, String)>,
    mode: ViewMode,
    // bộ lọc
    q: String,
    outcome: String,
    leg_id: String,
    cache_status: String,
    request_type: String,
    client_ids: Vec<String>,
    client_search: String,
    error_class: String,
    tag_filter: String,
    since_preset: String,
    // cờ triage (theo thứ tự TRIAGE_CHIPS)
    triage: [bool; 7],
    facets: Option<LogFacets>,
    // dữ liệu requests
    page: i64,
    total: i64,
    summary: std::collections::BTreeMap<String, f64>,
    items: Vec<LogRequestItem>,
    // FixedPos giữ cả vị trí nằm ngoài trang ngắn để dùng lại ở trang dài.
    selected: Option<usize>,
    selected_id: Option<String>,
    // dữ liệu turns
    turns: Vec<LogTurnItem>,
    turns_total: i64,
    turns_summary: std::collections::BTreeMap<String, f64>,
    turn_children: HashMap<String, TurnChildren>,
    expanded_turn: Option<String>,
    // trạng thái chung
    loading: bool,
    error: Option<String>,
    loaded_once: bool,
    dirty: bool,
    last_background: Option<Instant>,
    /// throttle-a: đã có sự kiện/poll cần tải lại tự động nhưng cổng
    /// 2 giây chưa cho tải (đang tải dở hoặc chưa đủ khoảng giãn).
    /// Tách riêng khỏi `dirty` để không đổi luật pill/dirty hiện hành.
    auto_pending: bool,
    /// Mốc bắt đầu lần tải bảng gần nhất của tab (mọi loại tải) —
    /// neo khoảng giãn cho tải tự động kế tiếp.
    last_load_started: Option<Instant>,
    load_generation: u64,
    refreshing_dirty: bool,
    // chi tiết
    panel: Option<DetailPanel>,
    pending_diag: Option<(String, Result<LogDiagnosticsResponse, String>)>,
    // tags
    // export
    export_note: Option<String>,
    exporting: bool,
    new_rows: i64,
    unseen_errors: i64,
    /// v0.1.14: yêu cầu "đưa hàng chọn vào tầm mắt" CHỈ trong đúng
    /// một frame — đặt bởi điều hướng phím ↑/↓. Bản cũ gọi
    /// scroll_to_me MỖI frame cho hàng đang chọn: hễ đã bấm vào một
    /// hàng (chọn còn giữ sau khi đóng panel) là cuộn chuột bị kéo
    /// ngược về hàng đó mãi — chủ báo 2026-12-10 16:12 "cuộn xuống
    /// 1 lúc chương trình tự cuộn lại lên đầu, ko xem đc row dưới".
    reveal_selected: bool,
    /// v0.1.13: id các request ở trang 1 của lần tải trước — nền cho cơ
    /// chế toast dự phòng theo DIFF lần tải (xem feed_toast).
    seen_page_ids: std::collections::HashSet<String>,
    /// Bỏ qua diff-toast ở lần tải kế tiếp (lần tải đầu, sau đổi lọc).
    suppress_diff_toast: bool,
}

const BACKGROUND_INTERVAL: Duration = Duration::from_secs(10);

#[derive(Debug, PartialEq, Eq)]
enum LiveAction {
    Ignore,
    Pill,
    Reload,
    MarkDirty,
    /// sseins-a: payload đủ vẽ dòng và khớp tab đang mở ở trang 1 —
    /// chèn dòng tại chỗ, KHÔNG gọi API (đường throttle là fallback
    /// cho payload thiếu trường).
    Insert,
}

/// throttle-a: khoảng giãn tối thiểu giữa hai lần tải lại TỰ ĐỘNG của cùng
/// một tab. Sự kiện SSE chỉ đánh dấu cần tải; tải thật tối đa 1 lần/2 giây
/// và không chồng lên lần tải chưa xong.
const AUTO_RELOAD_INTERVAL: Duration = Duration::from_secs(2);

/// Trần tải bảng đồng thời toàn app (health không tính; facets đi kèm tải
/// bảng). Chọn 2: một tải tab đang xem + một tải nền/tải tay kế tiếp; quá
/// trần thì xếp hàng gộp theo tab, lần mới nhất thắng khi tới lượt.
const MAX_CONCURRENT_LOADS: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LoadKind {
    Manual,
    Auto,
    Background,
}

impl LoadKind {
    /// Health chỉ đi kèm thao tác tay trên tab đang mở (kể cả lần tải đầu
    /// lúc khởi động qua start_load cũ) — tải tự động/poll/tải nền không
    /// gọi health theo mỗi lần tải.
    fn include_health(self, background: bool) -> bool {
        self == Self::Manual && !background
    }

    fn queue_priority(self) -> u8 {
        match self {
            Self::Manual => 3,
            Self::Auto => 2,
            Self::Background => 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GateDecision {
    LoadNow,
    Wait,
}

/// Quyết định tải tự động thuần (test được không cần UI/thread):
/// đang tải dở hoặc chưa qua khoảng giãn từ lần tải trước (bất kỳ loại
/// tải nào của tab) thì chờ; hết khoảng giãn và còn dấu cần tải thì tải.
fn auto_load_decision(
    now: Instant,
    loading: bool,
    pending: bool,
    last_started: Option<Instant>,
) -> GateDecision {
    if loading || !pending {
        return GateDecision::Wait;
    }
    match last_started {
        None => GateDecision::LoadNow,
        Some(t) if now.duration_since(t) >= AUTO_RELOAD_INTERVAL => GateDecision::LoadNow,
        Some(_) => GateDecision::Wait,
    }
}

/// Cổng theo loại tải: thao tác tay tải ngay không bị throttle tự động
/// chặn; tự động qua cổng 2 giây; tải nền đã qua cổng 10 giây riêng
/// (background_due) trước khi tới cổng này.
fn load_decision(
    kind: LoadKind,
    now: Instant,
    loading: bool,
    pending: bool,
    last_started: Option<Instant>,
) -> GateDecision {
    match kind {
        LoadKind::Manual => GateDecision::LoadNow,
        _ => auto_load_decision(now, loading, pending, last_started),
    }
}

/// Mốc SSE lần cuối được coi là sống (byte cuối hoặc event) — dùng để
/// phát hiện một lần MẤT kết nối rồi nối lại (sseins-a: đối chiếu API
/// đúng một lần cho tab đang mở sau reconnect).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SseReconnectWatch {
    /// Chưa từng sống (vừa khởi động) — nối đầu không phải reconnect.
    NeverConnected,
    /// Đang sống (đã thấy Connected/Activity/Event).
    Live,
    /// Đã từng sống nhưng đang mất (State Reconnecting/Lost sau Live).
    WasLiveNowDown,
}

/// Luật thuần cho đối chiếu-một-lần sau reconnect (test được không UI):
/// chỉ lần chuyển Down -> Live mới trả OneShot (đúng một lần cho đợt mất
/// kết nối đó); nối đầu (NeverConnected -> Live) không đối chiếu; Live ->
/// Live (byte/event tiếp theo) không lặp. Down tự đặt khi State
/// Reconnecting/Lost tới SAU khi đã Live — mất kết nối trước lần sống đầu
/// không tạo đối chiếu thừa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ReconnectTracker {
    watch: SseReconnectWatch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReconnectSignal {
    /// Vừa nối lại sau khi đã từng sống và bị mất -> đối chiếu một lần.
    ReconnectedAfterLoss,
    /// Không có tín hiệu đối chiếu.
    None,
}

impl ReconnectTracker {
    fn new() -> Self {
        Self { watch: SseReconnectWatch::NeverConnected }
    }

    /// Báo một mốc "sống" (State Connected / Activity / Event đầu).
    fn note_live(&mut self) -> ReconnectSignal {
        match self.watch {
            SseReconnectWatch::WasLiveNowDown => {
                self.watch = SseReconnectWatch::Live;
                ReconnectSignal::ReconnectedAfterLoss
            }
            _ => {
                self.watch = SseReconnectWatch::Live;
                ReconnectSignal::None
            }
        }
    }

    /// Báo một mốc "mất" (State Reconnecting/Lost). Chỉ Live -> Down mới
    /// ghi nhận (mất kết nối THẬT sau một thời gian sống).
    fn note_down(&mut self) {
        if self.watch == SseReconnectWatch::Live {
            self.watch = SseReconnectWatch::WasLiveNowDown;
        }
    }
}

impl Tab {
    // Payload SSE có thể thiếu trường. Chỉ loại khi chắc chắn không khớp.
    fn may_match(&self, item: &RequestLoggedEvent) -> bool {
        let client_id = item.effective_client_id();
        if !client_id.is_empty() && !self.matches_client(&client_id) {
            return false;
        }
        let outcome_owned = item.effective_outcome();
        let outcome = outcome_owned.as_str();
        if !matches!(outcome, "success" | "recovered" | "final_error" | "gate_blocked_all") {
            return true;
        }
        match self.outcome.as_str() {
            "200" => outcome == "success" || item.status_code == 200 || item.status_code == 0,
            "gate_blocked_only" => outcome == "gate_blocked_all",
            "recovered" | "final_error" => self.outcome == outcome,
            _ => true,
        }
    }

    fn can_reload_page(&self) -> bool {
        self.page == 1 && self.q.trim().is_empty()
    }

    /// sseins-a: sự kiện có KHỚP bộ lọc của tab này để chèn một dòng thật
    /// tại trang 1 không (đường KHÔNG gọi API) — phải chắc chắn khớp,
    /// không chắc như `may_match` thì KHÔNG chèn (caller giữ đường cũ).
    /// Xét: outcome (alias "200"/"gate_blocked_only" như may_match), tập
    /// client, leg (khớp leg_id hoặc một đoạn path_summary), loại request,
    /// giao thức (src_proto/protocol — tab không có bộ lọc giao thức
    /// riêng nên mặc định qua), lớp lỗi, cache status, tag và cờ triage
    /// suy được từ payload. Tab Lượt (Turns) không chèn dòng request.
    /// `q` không suy được từ payload nên chỉ chèn khi ô tìm trống;
    /// `since_preset` không xét (timestamp mới luôn trong cửa sổ nếu
    /// preset không phải "Tất cả" với mốc tương lai — payload cũ hơn
    /// mốc vẫn chèn được, lần tải tay kế tiếp sẽ khớp lại với server).
    fn matches_filter_for_insert(&self, item: &RequestLoggedEvent, row: &LogRequestItem) -> bool {
        if self.page != 1 {
            return false;
        }
        if !self.q.trim().is_empty() {
            return false;
        }
        // outcome (cùng luật alias với may_match, nhưng ở đây phải chắc chắn)
        let outcome_owned = item.effective_outcome();
        let outcome = outcome_owned.as_str();
        match self.outcome.as_str() {
            "" => {}
            "200" => {
                if !(outcome == "success" || item.status_code == 200 || row.status_code == 200) {
                    return false;
                }
            }
            "gate_blocked_only" => {
                if outcome != "gate_blocked_all" {
                    return false;
                }
            }
            "recovered" | "final_error" => {
                if outcome != self.outcome.as_str() {
                    return false;
                }
            }
            _ => {}
        }
        // tập client
        let client_id = item.effective_client_id();
        if !self.matches_client(&client_id) {
            return false;
        }
        // leg: khớp leg_id hoặc một đoạn (split "->"/"|") của path_summary
        if !self.leg_id.trim().is_empty() {
            let leg = self.leg_id.trim();
            let seg_hit = |seg: &str| seg.trim().trim_matches(|c: char| c == ' ' || c == '(' || c == ')') == leg;
            let item_path = if !item.path_summary.is_empty() { item.path_summary.as_str() } else { row.path_summary.as_str() };
            let in_path = item_path.split(['-', '>'])
                .collect::<Vec<_>>().join("-").split("->")
                .flat_map(|s| s.split('|'))
                .any(seg_hit);
            // Fallback đơn giản hơn: path chứa leg như một token độc lập.
            let token_hit = item_path
                .split(|c: char| c.is_whitespace() || c == '>' || c == '(' || c == ')' || c == '|')
                .any(|t| t.trim_matches('-') == leg);
            let item_leg = item.effective_leg_id();
            if item_leg.trim() != leg && !in_path && !token_hit {
                return false;
            }
        }
        // loại request (bundle `request` la nguon chinh, phang du phong)
        let req_type = if !row.request_type.is_empty() { row.request_type.as_str() } else { item.request_type.as_str() };
        if !self.request_type.is_empty() && req_type != self.request_type.as_str() {
            return false;
        }
        // lớp lỗi: final_error_class của payload (chấp cả attempt-less)
        if !self.error_class.is_empty() {
            let ec = row.final_error_class.as_deref().filter(|v| !v.trim().is_empty()).or_else(|| item.final_error_class.as_deref()).unwrap_or("").trim();
            if ec.is_empty() || ec != self.error_class.as_str() {
                return false;
            }
        }
        // cache status suy từ cached_tokens có mặt trong payload
        match self.cache_status.as_str() {
            "hit" => {
                if !(row.cached_tokens > 0 || item.cached_tokens.unwrap_or(0) > 0) {
                    return false;
                }
            }
            "miss" => {
                if row.cached_tokens != 0 || item.cached_tokens.unwrap_or(0) != 0 {
                    return false;
                }
            }
            _ => {}
        }
        // tag
        if !self.tag_filter.trim().is_empty()
            && !item.tags.iter().any(|t| t.tag == self.tag_filter.trim())
            && !row.tags.iter().any(|t| t.tag == self.tag_filter.trim())
        {
            return false;
        }
        // cờ triage suy được từ payload/dòng dựng
        let warn = item.warning_count.or(row.warning_count).unwrap_or(0);
        let drift = item.drift_count.or(row.drift_count).unwrap_or(0);
        if self.triage[0] && outcome != "recovered" {
            return false; // has_failover ≈ recovered (như stub filter)
        }
        if self.triage[1] && drift <= 0 {
            return false;
        }
        if self.triage[2] && warn <= 0 {
            return false;
        }
        // has_turn_limit / has_rc11_recovery: payload không có trường này
        // -> không chắc khớp, không chèn (fallback throttle xử lý).
        if self.triage[3] || self.triage[4] {
            return false;
        }
        if self.triage[5] {
            // protocol_bridged: src_proto != protocol khi cả hai có
            let bridged_src = item.src_proto.as_ref().or(row.src_proto.as_ref());
            let bridged_dst = item.protocol.as_ref().or(row.protocol.as_ref());
            let bridged = match (bridged_src, bridged_dst) {
                (Some(a), Some(b)) => a != b,
                _ => false,
            };
            if !bridged {
                return false;
            }
        }
        if self.triage[6] && (item.status_code == 499 || row.status_code == 499) {
            return false; // exclude_disconnected
        }
        let _ = row;
        true
    }

    /// sseins-a: chèn dòng dựng từ payload vào đầu `items` (trang 1),
    /// cắt đuôi theo `page_size`, `total +1`. Chống trùng theo request_id
    /// (đã có trong trang -> không chèn, trả false để caller đi đường cũ).
    /// Không đụng `selected`/`selected_id`/`panel`: StickyRow tự theo id
    /// ở vòng vẽ; FixedPos giữ nguyên số vị trí (hành vi hiện hành khi
    /// server chèn dòng mới ở đầu trang) và panel đang mở không đổi id.
    fn try_insert_live(&mut self, ev: &RequestLoggedEvent, page_size: i64) -> bool {
        let Some(row) = ev.to_row() else {
            return false;
        };
        if self.page != 1 || self.mode != ViewMode::Requests {
            return false;
        }
        if self.items.iter().any(|r| r.request_id == row.request_id) {
            return false;
        }
        if !self.matches_filter_for_insert(ev, &row) {
            return false;
        }
        let cap = page_size.max(1) as usize;
        self.items.insert(0, row);
        self.items.truncate(cap);
        self.total += 1;
        // giữ seen_page_ids nhất quán cho diff-toast dự phòng
        self.seen_page_ids.insert(ev.request_id.clone());
        true
    }

    /// sseins-a (tab nền): cùng một lần chèn như tab đang mở nhưng CHỈ khi
    /// tab đã load trang 1 (`loaded_once && page == 1`) — tab chưa nạp
    /// trang 1 thì giữ nguyên semantics badge/dirty cũ. Trả true nếu đã
    /// chèn: caller KHÔNG đặt dirty thêm cho sự kiện này (dòng đã tươi),
    /// nhưng badge lỗi chưa xem vẫn đếm như cũ ở `record_background`.
    fn try_insert_live_background(&mut self, ev: &RequestLoggedEvent, page_size: i64) -> bool {
        if !self.loaded_once || self.page != 1 {
            return false;
        }
        self.try_insert_live(ev, page_size)
    }

    /// sseins-a (tab Luot): su kien khop bo loc tab Luot de chen dong
    /// turn tai trang 1 - phai chac chan (bundle `prompt` hoac phang du
    /// truong). Truong khong suy duoc (leg, has_turn_limit/rc11) thi
    /// KHONG chen (fallback throttle lo tiep).
    fn matches_turn_filter_for_insert(&self, item: &RequestLoggedEvent, row: &LogTurnItem) -> bool {
        if self.page != 1 || !self.q.trim().is_empty() {
            return false;
        }
        let outcome = item.effective_outcome();
        match self.outcome.as_str() {
            "" => {}
            "200" => {
                if row.turn_status != "ok" && outcome != "success" {
                    return false;
                }
            }
            "recovered" => {
                if outcome != "recovered" && row.recovered_count <= 0 {
                    return false;
                }
            }
            "final_error" => {
                if row.turn_status != "error" && outcome != "final_error" {
                    return false;
                }
            }
            "gate_blocked_only" => {
                if outcome != "gate_blocked_all" && row.gate_blocked_count.unwrap_or(0) <= 0 {
                    return false;
                }
            }
            _ => {}
        }
        let client_id = item.effective_client_id();
        if !self.matches_client(&client_id) {
            return false;
        }
        if !self.leg_id.trim().is_empty() {
            return false;
        }
        if !self.request_type.is_empty()
            && !row.request_types.iter().any(|t| t == &self.request_type)
        {
            return false;
        }
        if !self.error_class.is_empty()
            && !row.error_classes.iter().any(|c| c == &self.error_class)
        {
            return false;
        }
        match self.cache_status.as_str() {
            "hit" => {
                if row.cached_tokens <= 0 {
                    return false;
                }
            }
            "miss" => {
                if row.cached_tokens != 0 {
                    return false;
                }
            }
            _ => {}
        }
        if !self.tag_filter.trim().is_empty()
            && !row.tags.iter().any(|t| t.tag == self.tag_filter.trim())
        {
            return false;
        }
        if self.triage[0] && row.recovered_count <= 0 && outcome != "recovered" {
            return false;
        }
        if self.triage[1] && row.drift_count.unwrap_or(0) <= 0 {
            return false;
        }
        if self.triage[2] && row.warning_count.unwrap_or(0) <= 0 {
            return false;
        }
        if self.triage[3] || self.triage[4] {
            return false;
        }
        if self.triage[5] {
            let bridged_src = item.src_proto.as_ref().or(row.src_proto.as_ref());
            let bridged_dst = item.protocol.as_ref().or(row.protocol.as_ref());
            let bridged = match (bridged_src, bridged_dst) {
                (Some(a), Some(b)) => a != b,
                _ => false,
            };
            if !bridged {
                return false;
            }
        }
        if self.triage[6]
            && (row.disconnected_count.unwrap_or(0) > 0 || item.status_code == 499)
        {
            return false;
        }
        true
    }

    /// sseins-a (tab Luot): chen dong turn dung tu payload vao dau
    /// `turns`, cat duoi theo page_size, `turns_total +1`, chong trung
    /// theo (session_id, turn_id). Khong dung selection/panel luot.
    fn try_insert_live_turn(&mut self, ev: &RequestLoggedEvent, page_size: i64) -> bool {
        if self.mode != ViewMode::Turns || self.page != 1 {
            return false;
        }
        let Some(row) = ev.to_turn_row() else {
            return false;
        };
        if self.turns.iter().any(|t| t.session_id == row.session_id && t.turn_id == row.turn_id) {
            return false;
        }
        if !self.matches_turn_filter_for_insert(ev, &row) {
            return false;
        }
        let cap = page_size.max(1) as usize;
        self.turns.insert(0, row);
        self.turns.truncate(cap);
        self.turns_total += 1;
        true
    }

    fn try_insert_live_turn_background(&mut self, ev: &RequestLoggedEvent, page_size: i64) -> bool {
        if !self.loaded_once || self.page != 1 {
            return false;
        }
        self.try_insert_live_turn(ev, page_size)
    }

    /// sseins-a: tab nay co chen duoc su kien tai cho (dung che do xem
    /// cua tab) khong - du truong ve dong + khop chac chan + chua trung.
    fn insertable_live(&self, item: &RequestLoggedEvent) -> bool {
        match self.mode {
            ViewMode::Requests => {
                item.is_full_row_payload()
                    && item.to_row().is_some_and(|row| {
                        !self.items.iter().any(|r| r.request_id == row.request_id)
                            && self.matches_filter_for_insert(item, &row)
                    })
            }
            ViewMode::Turns => {
                item.is_full_turn_payload()
                    && item.to_turn_row().is_some_and(|row| {
                        !self.turns.iter().any(|t| {
                            t.session_id == row.session_id && t.turn_id == row.turn_id
                        }) && self.matches_turn_filter_for_insert(item, &row)
                    })
            }
        }
    }

    fn live_action(
        &self, item: &RequestLoggedEvent, active: bool, live: bool, paused: bool,
    ) -> LiveAction {
        if !live {
            LiveAction::Ignore
        } else if active {
            if paused || !self.can_reload_page() {
                LiveAction::Pill
            } else if self.loading {
                // Đang tải dở: kết quả sắp về không gồm sự kiện này —
                // giữ đường tải bù qua cổng 2s (fallback), không chèn
                // vào danh sách sắp bị thay thế.
                LiveAction::MarkDirty
            } else if self.insertable_live(item) {
                // sseins-a: payload đủ + khớp chắc chắn -> chèn tại chỗ,
                // không gọi API. Thiếu trường/không khớp/trùng -> Reload
                // qua throttle 2s như cũ (fallback, không bão truy vấn).
                LiveAction::Insert
            } else {
                LiveAction::Reload
            }
        } else if !paused && self.may_match(item) {
            LiveAction::MarkDirty
        } else {
            LiveAction::Ignore
        }
    }

    /// Đếm badge lỗi chưa xem cho tab nền (tách từ record_background để
    /// đường chèn sseins-a giữ nguyên semantics badge khi đã chèn dòng).
    fn count_unseen_error(&mut self, item: &RequestLoggedEvent) {
        let outcome = item.effective_outcome();
        let client_id = item.effective_client_id();
        if outcome == "final_error"
            && (self.outcome.is_empty() || self.outcome == "final_error")
            && self.matches_client(&client_id)
        {
            self.unseen_errors += 1;
        }
    }

    fn record_background(&mut self, item: &RequestLoggedEvent, live: bool, paused: bool) {
        if self.live_action(item, false, live, paused) == LiveAction::MarkDirty {
            self.dirty = true;
        }
        // Badge chỉ đếm lỗi thực sự khớp, không xoá khi tải nền.
        self.count_unseen_error(item);
    }

    fn background_due(&self, now: Instant) -> bool {
        self.dirty && !self.loading && self.last_background
            .is_none_or(|last| now.duration_since(last) >= BACKGROUND_INTERVAL)
    }

    fn auto_decision(&self, now: Instant) -> GateDecision {
        auto_load_decision(now, self.loading, self.auto_pending, self.last_load_started)
    }

    fn note_auto_event(&mut self) {
        self.auto_pending = true;
    }

    /// Lấy quyền bắt đầu một lần tải tự động ngay tại `now`: chỉ khi cổng
    /// cho tải; lấy xong thì xoá dấu cần tải và neo mốc bắt đầu. Trả false
    /// (giữ dấu) khi đang tải dở hoặc chưa hết khoảng giãn 2 giây.
    fn take_auto_load(&mut self, now: Instant) -> bool {
        if self.auto_decision(now) != GateDecision::LoadNow {
            return false;
        }
        self.auto_pending = false;
        self.last_load_started = Some(now);
        true
    }

    /// Thời gian chờ còn lại tới khi cổng tự động có thể cho tải lại —
    /// dùng để hẹn repaint đúng mốc thay vì polling bận.
    fn auto_retry_delay(&self, now: Instant) -> Option<Duration> {
        if !self.auto_pending {
            return None;
        }
        if self.loading {
            return Some(Duration::from_millis(100));
        }
        match self.last_load_started {
            None => Some(Duration::from_millis(100)),
            Some(t) => {
                let elapsed = now.duration_since(t);
                if elapsed >= AUTO_RELOAD_INTERVAL {
                    Some(Duration::from_millis(100))
                } else {
                    Some(AUTO_RELOAD_INTERVAL - elapsed)
                }
            }
        }
    }

    fn activate(&mut self, running: bool) -> bool {
        self.unseen_errors = 0;
        (!self.loaded_once && !self.loading) || (running && self.dirty)
    }

    fn begin_load(&mut self) {
        self.load_generation += 1;
        self.loading = true;
        self.error = None;
        // Lấy cờ ngay: sự kiện mới trong lúc tải phải giữ cờ cho lần sau.
        self.refreshing_dirty |= std::mem::take(&mut self.dirty);
    }

    /// Trả về true nếu có sự kiện khác đến sau lúc bắt đầu tải.
    fn finish_load(&mut self, failed: bool) -> bool {
        let pending = self.dirty;
        self.loading = false;
        self.loaded_once = true;
        self.dirty |= failed && self.refreshing_dirty;
        self.refreshing_dirty = false;
        pending
    }

    /// throttle-b: hợp nhất yêu cầu tải bù khi xong một lần tải.
    /// `pending` là dirty tích lũy TRONG lúc tải (do `finish_load` trả về,
    /// tức dirty đặt ở cả đường không qua `note_auto_event` — ví dụ tab
    /// nền dirty rồi được kích hoạt tải, hoặc dirty của lỗi). Chỉ hợp
    /// nhất khi lần tải KHÔNG thất bại: đường lỗi cũ giữ dirty và không
    /// tự tạo vòng lặp tải khi không có sự kiện mới. Tải bù vẫn phải qua
    /// cổng 2 giây/không chồng ở `take_auto_load`, không tải ngay tại đây.
    fn merge_dirty_follow_up(&mut self, pending: bool, failed: bool) {
        if pending && !failed {
            self.auto_pending = true;
        }
    }

    fn blank(uid: u64) -> Self {
        Self {
            uid,
            custom_name: String::new(),
            restore_panel_id: String::new(),
            restore_expanded: None,
            mode: ViewMode::Requests,
            q: String::new(),
            outcome: String::new(),
            leg_id: String::new(),
            cache_status: String::new(),
            request_type: String::new(),
            client_ids: Vec::new(),
            client_search: String::new(),
            error_class: String::new(),
            tag_filter: String::new(),
            since_preset: "1h".to_string(),
            triage: [false; 7],
            facets: None,
            page: 1,
            total: 0,
            summary: Default::default(),
            items: Vec::new(),
            selected: None,
            selected_id: None,
            turns: Vec::new(),
            turns_total: 0,
            turns_summary: Default::default(),
            turn_children: HashMap::new(),
            expanded_turn: None,
            loading: false,
            error: None,
            loaded_once: false,
            dirty: false,
            last_background: None,
            auto_pending: false,
            last_load_started: None,
            load_generation: 0,
            refreshing_dirty: false,
            panel: None,
            pending_diag: None,
            export_note: None,
            exporting: false,
            new_rows: 0,
            unseen_errors: 0,
            reveal_selected: false,
            seen_page_ids: std::collections::HashSet::new(),
            suppress_diff_toast: true,
        }
    }

    fn from_cfg(uid: u64, tc: &crate::config::TabCfg) -> Self {
        let mut t = Self::blank(uid);
        t.custom_name = tc.name.clone();
        t.mode = if tc.view_mode == "turns" { ViewMode::Turns } else { ViewMode::Requests };
        t.q = tc.q.clone();
        t.outcome = tc.outcome.clone();
        t.leg_id = tc.leg_id.clone();
        t.cache_status = tc.cache_status.clone();
        t.request_type = tc.request_type.clone();
        t.client_ids = tc.client_ids.clone();
        t.error_class = tc.error_class.clone();
        t.tag_filter = tc.tag_filter.clone();
        if SINCE_PRESETS.iter().any(|(_, v, _)| *v == tc.since_preset) {
            t.since_preset = tc.since_preset.clone();
        }
        t.triage = tc.triage;
        t.page = tc.page.max(1);
        t.restore_panel_id = tc.panel_request_id.clone();
        t.restore_expanded = tc.expanded.clone();
        t
    }

    fn to_cfg(&self) -> crate::config::TabCfg {
        crate::config::TabCfg {
            name: self.custom_name.clone(),
            view_mode: match self.mode {
                ViewMode::Requests => "requests",
                ViewMode::Turns => "turns",
            }
            .to_string(),
            q: self.q.clone(),
            outcome: self.outcome.clone(),
            leg_id: self.leg_id.clone(),
            cache_status: self.cache_status.clone(),
            request_type: self.request_type.clone(),
            client_ids: self.client_ids.clone(),
            error_class: self.error_class.clone(),
            tag_filter: self.tag_filter.clone(),
            since_preset: self.since_preset.clone(),
            triage: self.triage,
            page: self.page,
            panel_request_id: self
                .panel
                .as_ref()
                .map(|p| p.id.clone())
                .unwrap_or_else(|| self.restore_panel_id.clone()),
            expanded: self
                .expanded_turn
                .as_ref()
                .and_then(|key| {
                    self.turns
                        .iter()
                        .find(|t| &turn_key(t) == key)
                        .map(|t| (t.session_id.clone(), t.turn_id.clone()))
                })
                .or_else(|| self.restore_expanded.clone()),
        }
    }

    /// Sao chép bộ lọc sang tab mới (nút +): dữ liệu/panel không theo.
    fn clone_filters(&self, uid: u64) -> Self {
        let mut t = Self::from_cfg(uid, &self.to_cfg());
        t.custom_name = String::new();
        t.page = 1;
        t.restore_panel_id = String::new();
        t.restore_expanded = None;
        t
    }

    fn since_ts(&self) -> Option<f64> {
        SINCE_PRESETS
            .iter()
            .find(|(_, v, _)| *v == self.since_preset)
            .and_then(|(_, _, secs)| if *secs > 0 { Some(now_epoch() - *secs as f64) } else { None })
    }

    fn query(&self, page_size: i64) -> LogQuery {
        LogQuery {
            page: self.page,
            page_size,
            q: self.q.clone(),
            outcome: self.outcome.clone(),
            leg_id: self.leg_id.clone(),
            cache_status: self.cache_status.clone(),
            request_type: self.request_type.clone(),
            client_id: self.client_ids.first().cloned().unwrap_or_default(),
            tag: self.tag_filter.clone(),
            error_class: self.error_class.clone(),
            warning_code: String::new(),
            trace_id: String::new(),
            since_ts: self.since_ts(),
            has_failover: self.triage[0],
            has_drift: self.triage[1],
            has_warnings: self.triage[2],
            has_turn_limit: self.triage[3],
            has_rc11_recovery: self.triage[4],
            protocol_bridged: self.triage[5],
            exclude_disconnected: self.triage[6],
        }
    }

    fn matches_client(&self, id: &str) -> bool {
        self.client_ids.is_empty() || self.client_ids.iter().any(|s| s == id)
    }

    fn client_summary(&self, known: &[(String, String)], compact: bool) -> String {
        if self.client_ids.is_empty() {
            return "Tất cả".into();
        }
        let names: Vec<_> = self.client_ids.iter().take(2).map(|id| {
            let label = known.iter().find(|(key, _)| key == id)
                .map(|(_, name)| name).filter(|s| !s.is_empty()).unwrap_or(id);
            if compact { head_truncate(label, 18) } else { label.clone() }
        }).collect();
        let mut text = names.join(", ");
        if self.client_ids.len() > 2 {
            text.push_str(&format!(" (+{})", self.client_ids.len() - 2));
        }
        text
    }

    fn display_name(&self, known_clients: &[(String, String)]) -> String {
        if !self.custom_name.trim().is_empty() {
            return self.custom_name.clone();
        }
        let mut parts: Vec<String> = vec![match self.mode {
            ViewMode::Requests => "Request".to_string(),
            ViewMode::Turns => "Lượt".to_string(),
        }];
        match self.outcome.as_str() {
            "final_error" => parts.push("Lỗi cuối".to_string()),
            "recovered" => parts.push("Đã cứu".to_string()),
            "200" => parts.push("Thành công".to_string()),
            "gate_blocked_only" => parts.push("Cổng chặn".to_string()),
            _ => {}
        }
        if !self.client_ids.is_empty() {
            parts.push(self.client_summary(known_clients, true));
        }
        if !self.leg_id.is_empty() {
            parts.push(self.leg_id.clone());
        }
        if !self.q.trim().is_empty() {
            parts.push(format!("“{}”", self.q.trim()));
        }
        if parts.len() == 1 {
            parts.push("Tất cả".to_string());
        }
        if !self.since_preset.is_empty() {
            let preset = SINCE_PRESETS
                .iter()
                .find(|(_, v, _)| *v == self.since_preset)
                .map(|(l, _, _)| *l)
                .unwrap_or("1H");
            parts.push(preset.to_string());
        }
        parts.join(" · ")
    }
}

pub struct NhLogsApp {
    cfg: Config,
    tabs: Vec<Tab>,
    active: usize,
    next_tab_uid: u64,
    /// Tab đang đổi tên bằng bấm đúp + nội dung đang gõ.
    renaming: Option<usize>,
    rename_buf: String,
    /// Đang áp kết quả thread nền cho tab đang mở hay tab nền
    /// (toast diff chỉ bắn cho tab đang mở).
    handling_active_tab: bool,
    /// Id đã bắn toast (cả đường SSE lẫn diff) — chống toast trùng.
    toasted_ids: std::collections::HashSet<String>,
    page_size: i64,
    health: Option<HealthResponse>,
    health_error: Option<String>,
    all_tags: Vec<String>,
    // SSE / LIVE
    live_on: bool,
    paused: bool,
    sse_state: ConnState,
    sse_routing_version: Option<serde_json::Value>,
    last_event_at: Option<Instant>,
    /// sseins-a: theo dõi Live -> Down -> Live để đối chiếu API đúng
    /// một lần cho tab đang mở sau reconnect (không đối chiếu định kỳ).
    reconnect_tracker: ReconnectTracker,
    sse_stop: Arc<AtomicBool>,
    // poll dự phòng khi SSE hỏng (v0.1.2): mốc poll gần nhất
    last_poll_at: Instant,
    /// throttle-a: số lần tải bảng đang bay toàn app + hàng đợi gộp theo
    /// tab khi đã chạm MAX_CONCURRENT_LOADS. Mỗi Msg::Logs/Msg::Turns về
    /// là một lần tải hoàn tất (kể cả bị bỏ vì cũ/đóng tab) nên bộ đếm
    /// được nhả ngay khi nhận kết quả, trước mọi đường `continue`.
    in_flight_loads: usize,
    queued_loads: Vec<(u64, LoadKind)>,
    // toast
    grouper: ToastGrouper,
    toasts: Vec<ToastCard>,
    /// v0.1.18: cửa sổ toast tồn tại thường trực ở trạng thái ẩn,
    /// có lỗi mới hiện lên — không tạo/huỷ cửa sổ theo từng toast nữa
    /// (mỗi lần tạo mới, Windows vẽ một nhịp cửa sổ to giữa màn hình
    /// rồi mới thu về góc; chủ phàn nàn 2026-12-11).
    toast_visible: bool,
    next_toast_id: u64,
    // native
    tray: Option<TrayHandle>,
    tray_tooltip_cache: String,
    // kênh action từ thread pump sự kiện tray (v0.1.3 — xem tray.rs)
    tray_rx: Option<Receiver<TrayAction>>,
    // đang thoát thật: close_requested không còn bị chặn xuống tray nữa
    quitting: bool,
    // lỗi mở Web UI gần nhất (hiện ở topbar, không nuốt im lặng)
    browser_note: Option<String>,
    show_settings: bool,
    changelog: Option<crate::changelog::Changelog>,
    theme_applied: bool,
    started_hidden: bool,
    /// v0.1.11: cửa sổ sinh ngoài màn hình 1×1 (start_in_tray) và chưa
    /// từng được đưa về hình học thật — lần Show đầu tiên phải khôi
    /// phục vị trí/kích thước, và sync hình học phải bỏ qua trạng thái
    /// sinh này kẻo ghi đè hình học đã nhớ bằng (-32000,-32000)/1×1.
    offscreen_start: bool,
    /// v0.1.13: chế độ thu nhỏ — cửa sổ chỉ còn header + 3 dòng log đầu
    /// tiên, nền trong suốt 65% (opacity 0.65 qua Win32 layered window).
    mini_mode: bool,
    mini_applied: bool,
    // cửa sổ đang ẩn xuống tray — khi ẩn, update() tự hẹn repaint 400ms
    // để còn rút sự kiện tray (v0.1.4, xem update()).
    window_hidden: bool,
    /// v0.1.9: đồng bộ state cần nhớ (bộ lọc/LIVE/hình học) xuống config.
    state_dirty: bool,
    last_state_save: Instant,
    /// v0.1.16: tự cập nhật từ GitHub Releases.
    update_state: UpdateState,
    /// Token GitHub đã lưu xuống đĩa gần nhất — ô nhập đổi là tự lưu
    /// ngay, không bắt chủ nhớ bấm Lưu (v0.1.17, sau vụ dán token
    /// xong app vẫn báo chưa có token).
    saved_github_token: String,
    /// Bản dịch thông báo lỗi đã bấm Dịch (cache theo nội dung gốc).
    translations: std::collections::HashMap<String, TranslationState>,
    /// Cấu hình dịch đã lưu gần nhất (provider, url, key, model,
    /// protocol) — đổi là tự lưu như token GitHub.
    saved_translate_cfg: (String, String, String, String, String),
    /// Kiểm tra lặng lẽ lúc mở app: chỉ hiện khi có bản mới, lỗi/
    /// đã-mới-nhất thì im lặng về Idle.
    update_quiet: bool,
    update_checked_once: bool,
    // kênh
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    ctx_handle: Arc<Mutex<Option<egui::Context>>>,
}

impl std::ops::Deref for NhLogsApp {
    type Target = Tab;
    fn deref(&self) -> &Tab {
        &self.tabs[self.active]
    }
}

impl std::ops::DerefMut for NhLogsApp {
    fn deref_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }
}

fn now_epoch() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

fn turn_key(t: &LogTurnItem) -> String {
    format!("{}\u{1f}{}", t.session_id, t.turn_id)
}

/// Cắt chuỗi theo đầu (giữ phần đầu quan trọng nhất) với "…" khi quá ngân
/// sách ký tự — dùng cho ô Đường đi 1 dòng.
fn head_truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    if max_chars <= 1 {
        return "…".to_string();
    }
    let head: String = s.chars().take(max_chars - 1).collect();
    format!("{head}…")
}

/// Mở URL bằng trình duyệt mặc định của OS (không crate ngoài).
/// Trả Result để UI hiện lỗi — TUYỆT ĐỐI không nuốt lỗi im lặng.
///
/// Windows: bản cũ dùng `cmd /C start` — cmd là tiến trình console, spawn
/// từ app GUI-subsystem (không console) hỏng im lặng, chủ dự án bấm "Mở
/// Web UI" không thấy gì (v0.1.2). Nay dùng `rundll32 url.dll,
/// FileProtocolHandler <url>` — đường mở URL chuẩn không cần console.
fn open_browser(url: &str) -> Result<(), String> {
    crate::tray::open_url(url)
}

impl NhLogsApp {
    pub fn new(cfg: Config) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        let page_size = cfg.page_size;
        // v0.1.22: khôi phục bộ tab đã nhớ; config cũ (chưa có tabs)
        // dựng một tab từ các trường bộ lọc đơn của v0.1.9.
        let tab_cfgs: Vec<crate::config::TabCfg> = if cfg.tabs.is_empty() {
            vec![crate::config::TabCfg {
                name: String::new(),
                view_mode: cfg.view_mode.clone(),
                q: String::new(),
                outcome: cfg.outcome.clone(),
                leg_id: cfg.leg_id.clone(),
                cache_status: cfg.cache_status.clone(),
                request_type: cfg.request_type.clone(),
                client_ids: (!cfg.client_id.trim().is_empty())
                    .then(|| cfg.client_id.trim().to_string()).into_iter().collect(),
                error_class: cfg.error_class.clone(),
                tag_filter: cfg.tag_filter.clone(),
                since_preset: cfg.since_preset.clone(),
                triage: cfg.triage,
                page: 1,
                panel_request_id: String::new(),
                expanded: None,
            }]
        } else {
            cfg.tabs.clone()
        };
        let tabs: Vec<Tab> = tab_cfgs
            .iter()
            .enumerate()
            .map(|(i, tc)| Tab::from_cfg(i as u64 + 1, tc))
            .collect();
        let next_tab_uid = tabs.len() as u64 + 1;
        let active = cfg.active_tab.min(tabs.len() - 1);
        let saved_live_on = cfg.live_on;
        let tray = crate::tray::create("NH Logs — đang kết nối…");
        let offscreen_start = cfg.start_in_tray && tray.is_some();
        let saved_mini_mode = cfg.mini_mode;
        let mut app = Self {
            changelog: crate::changelog::Changelog::on_start(&cfg.changelog_seen_version),
            cfg,
            tabs,
            active,
            next_tab_uid,
            renaming: None,
            rename_buf: String::new(),
            handling_active_tab: true,
            toasted_ids: std::collections::HashSet::new(),
            page_size,
            health: None,
            health_error: None,
            all_tags: Vec::new(),
            live_on: saved_live_on,
            paused: false,
            sse_state: ConnState::Reconnecting,
            sse_routing_version: None,
            last_event_at: None,
            reconnect_tracker: ReconnectTracker::new(),
            sse_stop: Arc::new(AtomicBool::new(false)),
            last_poll_at: Instant::now(),
            in_flight_loads: 0,
            queued_loads: Vec::new(),
            grouper: ToastGrouper::new(),
            toasts: Vec::new(),
            toast_visible: false,
            next_toast_id: 1,
            tray,
            tray_tooltip_cache: String::new(),
            tray_rx: None,
            quitting: false,
            browser_note: None,
            show_settings: false,
            theme_applied: false,
            started_hidden: false,
            offscreen_start,
            mini_mode: saved_mini_mode,
            mini_applied: false,
            update_state: UpdateState::Idle,
            saved_github_token: String::new(),
            translations: std::collections::HashMap::new(),
            saved_translate_cfg: (
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
            ),
            update_quiet: false,
            update_checked_once: false,
            window_hidden: false,
            state_dirty: false,
            last_state_save: Instant::now(),
            tx,
            rx,
            ctx_handle: Arc::new(Mutex::new(None)),
        };
        // Tray có thật mới dựng kênh action + thread pump sự kiện riêng —
        // pump sống độc lập với egui update() nên cửa sổ ẩn vẫn nhận được
        // menu/click tray (v0.1.3; bản cũ poll trong update() nên tray chết
        // ngay khi cửa sổ ẩn). Không tray → đóng cửa sổ là thoát bình thường.
        if let Some(handle) = &app.tray {
            let (atx, arx) = std::sync::mpsc::channel::<TrayAction>();
            handle.spawn_event_pump(atx, app.ctx_handle.clone(), app.cfg.base_url.clone());
            app.tray_rx = Some(arx);
        }
        app.discover_clients();
        app.start_load();
        app.load_tags_list();
        app.start_sse();
        app
    }

    fn query(&self) -> LogQuery {
        self.tabs[self.active].query(self.page_size)
    }

    fn wake_ctx(&self) {
        if let Ok(slot) = self.ctx_handle.lock() {
            if let Some(ctx) = slot.as_ref() {
                ctx.request_repaint();
            }
        }
    }

    /// Kiểm tra bản mới trên GitHub Releases ở thread nền (v0.1.16).
    /// quiet=true: kiểm tra tự động lúc mở app — chỉ nổi lên khi có
    /// bản mới, còn lại im lặng.
    fn start_update_check(&mut self, quiet: bool) {
        if matches!(self.update_state, UpdateState::Checking | UpdateState::Downloading(_)) {
            return;
        }
        if self.cfg.github_token.trim().is_empty() {
            if !quiet {
                self.update_state = UpdateState::Failed(
                    "Chưa có token GitHub — dán vào ô 'Token GitHub (cập nhật)' trong Cấu hình"
                        .to_string(),
                );
                self.show_settings = true;
            }
            return;
        }
        self.update_quiet = quiet;
        if !quiet {
            self.update_state = UpdateState::Checking;
        }
        let tx = self.tx.clone();
        let token = self.cfg.github_token.clone();
        let ctx_handle = self.ctx_handle.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::UpdateCheck(crate::update::check_latest(&token)));
            if let Ok(slot) = ctx_handle.lock() {
                if let Some(ctx) = slot.as_ref() {
                    ctx.request_repaint();
                }
            }
        });
    }

    /// Tải bản mới về rồi tự thay exe + khởi động lại (v0.1.16).
    fn start_update_download(&mut self, info: crate::update::ReleaseInfo) {
        self.update_state = UpdateState::Downloading(0);
        crate::log::line(&format!("update: downloading {} ({} bytes)", info.tag, info.size));
        let tx = self.tx.clone();
        let token = self.cfg.github_token.clone();
        let ctx_handle = self.ctx_handle.clone();
        std::thread::spawn(move || {
            let result = crate::update::update_tmp_path().and_then(|dest| {
                let tx2 = tx.clone();
                let ctx2 = ctx_handle.clone();
                crate::update::download(&token, &info.asset_url, &dest, move |pct| {
                    let _ = tx2.send(Msg::UpdateProgress(pct));
                    if let Ok(slot) = ctx2.lock() {
                        if let Some(ctx) = slot.as_ref() {
                            ctx.request_repaint();
                        }
                    }
                })
                .map(|()| dest)
            });
            let _ = tx.send(Msg::UpdateDownloaded(result));
            if let Ok(slot) = ctx_handle.lock() {
                if let Some(ctx) = slot.as_ref() {
                    ctx.request_repaint();
                }
            }
        });
    }

    /// Dịch một thông báo lỗi sang tiếng Việt ở thread nền (v0.1.20).
    /// Chỉ chạy khi chủ bấm nút Dịch — không tự dịch.
    fn start_translate(&mut self, text: String) {
        let key = translate_cache_key(
            &format!(
                "{}:{}",
                self.cfg.translate_provider, self.cfg.translate_ai_protocol
            ),
            &text,
        );
        if matches!(
            self.translations.get(&key),
            Some(TranslationState::Pending) | Some(TranslationState::Done(_))
        ) {
            return;
        }
        if self.translations.len() > 200 {
            self.translations.clear();
        }
        self.translations
            .insert(key.clone(), TranslationState::Pending);
        let tcfg = crate::translate::TranslateConfig {
            provider: self.cfg.translate_provider.clone(),
            ai_url: self.cfg.translate_ai_url.clone(),
            ai_key: self.cfg.translate_ai_key.clone(),
            ai_model: self.cfg.translate_ai_model.clone(),
            ai_protocol: self.cfg.translate_ai_protocol.clone(),
        };
        let tx = self.tx.clone();
        let ctx_handle = self.ctx_handle.clone();
        std::thread::spawn(move || {
            let result = crate::translate::translate_to_vi(&tcfg, &text);
            let _ = tx.send(Msg::Translated { key, result });
            if let Ok(slot) = ctx_handle.lock() {
                if let Some(ctx) = slot.as_ref() {
                    ctx.request_repaint();
                }
            }
        });
    }

    /// Tải tay tab đang mở: ngay lập tức (chỉ chịu trần đồng thời toàn
    /// app), health đi kèm. Mọi thao tác người dùng cũ (Tải lại, đổi
    /// lọc/trang/tab, phím tắt, khởi động) giữ nguyên đường này.
    fn start_load(&mut self) {
        self.start_tab_load(self.active, LoadKind::Manual, Instant::now());
    }

    /// Cổng vào mọi lần tải bảng: còn chỗ thì tải ngay, hết chỗ thì xếp
    /// hàng gộp theo tab (lần mới nhất thắng). Quyết định throttle tự
    /// động nằm ở try_dispatch_auto; tải tay/tải nền đi thẳng qua đây.
    fn start_tab_load(&mut self, idx: usize, kind: LoadKind, now: Instant) {
        if self.in_flight_loads >= MAX_CONCURRENT_LOADS {
            self.enqueue_load(self.tabs[idx].uid, kind);
            return;
        }
        self.spawn_tab_load(idx, kind, now);
    }

    fn enqueue_load(&mut self, uid: u64, kind: LoadKind) {
        if let Some(entry) = self.queued_loads.iter_mut().find(|(u, _)| *u == uid) {
            if kind.queue_priority() > entry.1.queue_priority() {
                entry.1 = kind;
            }
        } else {
            self.queued_loads.push((uid, kind));
        }
    }

    /// Đánh dấu cần tải lại tự động rồi xin cổng 2 giây cho tab đang mở.
    fn request_auto_reload(&mut self, now: Instant) {
        let idx = self.active;
        self.tabs[idx].note_auto_event();
        self.try_dispatch_auto(idx, now);
    }

    /// Cho tải tự động của một tab đi qua cổng nếu tới lượt; hết chỗ đồng
    /// thời thì xếp hàng (dấu cần tải giữ nguyên tới khi tải thật bắt đầu).
    fn try_dispatch_auto(&mut self, idx: usize, now: Instant) -> bool {
        if idx >= self.tabs.len()
            || self.tabs[idx].auto_decision(now) != GateDecision::LoadNow
        {
            return false;
        }
        let started = self.in_flight_loads < MAX_CONCURRENT_LOADS;
        self.start_tab_load(idx, LoadKind::Auto, now);
        started
    }

    /// Tick cổng tự động cho mọi tab còn dấu cần tải (gọi mỗi frame):
    /// tôn trọng LIVE/tạm dừng và luật chỉ tự tải ở trang 1 không ô tìm
    /// của tab đang mở; tab nền chỉ còn dấu của lúc còn đang mở.
    fn try_auto_reloads(&mut self, now: Instant) {
        if !self.live_on || self.paused {
            return;
        }
        for idx in 0..self.tabs.len() {
            if !self.tabs[idx].auto_pending {
                continue;
            }
            if idx == self.active && !self.tabs[idx].can_reload_page() {
                continue;
            }
            self.try_dispatch_auto(idx, now);
        }
    }

    /// Rút hàng đợi khi còn chỗ đồng thời. Truy vấn dựng tại lúc tải thật
    /// nên lọc mới nhất của tab luôn thắng; tải tự động đã bị tải tay xoá
    /// dấu thì bỏ, tải nền của tab nay đã đang mở cũng bỏ.
    fn dispatch_queued_loads(&mut self) {
        let now = Instant::now();
        while self.in_flight_loads < MAX_CONCURRENT_LOADS && !self.queued_loads.is_empty() {
            let (uid, kind) = self.queued_loads.remove(0);
            let Some(idx) = self.tabs.iter().position(|t| t.uid == uid) else {
                continue;
            };
            match kind {
                LoadKind::Auto => {
                    if !self.tabs[idx].auto_pending
                        || !self.live_on
                        || self.paused
                        || (idx == self.active && !self.tabs[idx].can_reload_page())
                    {
                        continue;
                    }
                    if self.tabs[idx].auto_decision(now) != GateDecision::LoadNow {
                        self.queued_loads.insert(0, (uid, kind));
                        break;
                    }
                    self.spawn_tab_load(idx, kind, now);
                }
                LoadKind::Manual => self.spawn_tab_load(idx, kind, now),
                LoadKind::Background => {
                    if idx != self.active {
                        self.spawn_tab_load(idx, kind, now);
                    }
                }
            }
        }
    }

    /// Tải thật một lần tải bảng ở thread nền. Health chỉ kèm tải tay tab
    /// đang mở; facets đi kèm đúng lần tải này (chế độ Requests). Bất kỳ
    /// lần tải thật nào cũng xoá dấu cần tải tự động của tab (truy vấn sau
    /// sự kiện nên đã gồm thay đổi đó) và neo mốc cho cổng 2 giây.
    fn spawn_tab_load(&mut self, idx: usize, kind: LoadKind, now: Instant) {
        let background = idx != self.active;
        let include_health = kind.include_health(background);
        let tab = &mut self.tabs[idx];
        tab.last_load_started = Some(now);
        tab.auto_pending = false;
        tab.begin_load();
        if background {
            tab.last_background = Some(now);
        }
        let generation = tab.load_generation;
        let tab_uid = tab.uid;
        let tx = self.tx.clone();
        let base = self.cfg.base_url.clone();
        let query = tab.query(self.page_size);
        let ids = tab.client_ids.clone();
        let mode = tab.mode;
        let ctx_handle = self.ctx_handle.clone();
        self.in_flight_loads += 1;
        std::thread::spawn(move || {
            match ApiClient::new(&base) {
                Ok(client) => {
                    if include_health {
                        let _ = tx.send(Msg::Health(client.health()));
                    }
                    match mode {
                        ViewMode::Requests => {
                            let _ = tx.send(Msg::Logs { tab: tab_uid, generation, clients: ids.clone(), result: client.requests_for(&query, &ids) });
                            // facets cho số đếm chip — lỗi thì giữ facets cũ
                            let _ = tx.send(Msg::Facets { tab: tab_uid, generation, result: client.facets(&query.facets_variant()) });
                        }
                        ViewMode::Turns => {
                            let _ = tx.send(Msg::Turns { tab: tab_uid, generation, clients: ids.clone(), result: client.turns_for(&query, &ids) });
                        }
                    }
                }
                Err(e) => {
                    if include_health {
                        let _ = tx.send(Msg::Health(Err(e.clone())));
                    }
                    match mode {
                        ViewMode::Requests => {
                            let _ = tx.send(Msg::Logs { tab: tab_uid, generation, clients: ids.clone(), result: Err(e) });
                        }
                        ViewMode::Turns => {
                            let _ = tx.send(Msg::Turns { tab: tab_uid, generation, clients: ids.clone(), result: Err(e) });
                        }
                    }
                }
            }
            if let Ok(slot) = ctx_handle.lock() {
                if let Some(ctx) = slot.as_ref() {
                    ctx.request_repaint();
                }
            }
        });
    }

    // Một trang rộng, không kế thừa bất kỳ bộ lọc nào của tab.
    fn discover_clients(&self) {
        let tx = self.tx.clone();
        let base = self.cfg.base_url.clone();
        let ctx = self.ctx_handle.clone();
        std::thread::spawn(move || {
            let Ok(api) = ApiClient::new(&base) else { return };
            let q = LogQuery { page: 1, page_size: 1000, ..Default::default() };
            if let Ok(page) = api.log_requests(&q) {
                let mut seen = std::collections::HashSet::new();
                let pairs = page.items.into_iter().filter(|r| seen.insert(r.client_id.clone()))
                    .map(|r| (r.client_id, r.client_label)).collect();
                let _ = tx.send(Msg::Clients(pairs));
                if let Ok(slot) = ctx.lock() {
                    if let Some(ctx) = slot.as_ref() { ctx.request_repaint(); }
                }
            }
        });
    }

    fn load_tags_list(&self) {
        let tx = self.tx.clone();
        let base = self.cfg.base_url.clone();
        let ctx_handle = self.ctx_handle.clone();
        std::thread::spawn(move || {
            if let Ok(client) = ApiClient::new(&base) {
                if let Ok(tags) = client.tags_list() {
                    let _ = tx.send(Msg::TagsList(tags));
                }
            }
            if let Ok(slot) = ctx_handle.lock() {
                if let Some(ctx) = slot.as_ref() {
                    ctx.request_repaint();
                }
            }
        });
    }

    fn apply_filter_change(&mut self) {
        self.page = 1;
        self.new_rows = 0;
        self.suppress_diff_toast = true;
        self.start_load();
    }

    /// Nhãn chip outcome kèm số đếm facet (chế độ Requests): "Tất cả (119)".
    /// Facet outcomes dùng outcome_category thật: success/recovered/
    /// final_error/gate_blocked_all (probe daemon v0.7.13).
    fn outcome_chip_label(&self, label: &str, value: &str) -> String {
        if self.mode != ViewMode::Requests {
            return label.to_string();
        }
        match &self.facets {
            Some(f) => {
                let n = match value {
                    "" => f.total,
                    "200" => f.outcome_count("success"),
                    "recovered" => f.outcome_count("recovered"),
                    "final_error" => f.outcome_count("final_error"),
                    "gate_blocked_only" => f.outcome_count("gate_blocked_all"),
                    _ => 0,
                };
                format!("{} ({})", label, format::format_number(n))
            }
            None => label.to_string(),
        }
    }

    /// Nhãn chip triage: kèm "(n)" khi facet counter > 0 (Web UI ẩn số 0).
    fn triage_chip_label(&self, idx: usize) -> String {
        let (label, key) = TRIAGE_CHIPS[idx];
        if let Some(f) = &self.facets {
            let c = &f.counters;
            let n = match key {
                "has_failover" => c.has_failover,
                "has_drift" => c.has_drift,
                "has_warnings" => c.has_warnings,
                "has_turn_limit" => c.has_turn_limit,
                "has_rc11_recovery" => c.has_rc11_recovery,
                "protocol_bridged" => c.protocol_bridged,
                "exclude_disconnected" => c.disconnected,
                _ => 0,
            };
            if n > 0 {
                return format!("{} ({})", label, format::format_number(n));
            }
        }
        label.to_string()
    }

    fn total_pages(&self) -> i64 {
        if self.page_size <= 0 {
            return 1;
        }
        let total = match self.mode {
            ViewMode::Requests => self.total,
            ViewMode::Turns => self.turns_total,
        };
        ((total + self.page_size - 1) / self.page_size).max(1)
    }

    // ---------- SSE ----------

    fn start_sse(&mut self) {
        self.sse_stop = Arc::new(AtomicBool::new(false));
        let stop = self.sse_stop.clone();
        let tx = self.tx.clone();
        let base = self.cfg.base_url.clone();
        let ctx_handle = self.ctx_handle.clone();
        // SseMsg -> Msg::Sse qua 1 thread chuyển tiếp nhỏ để giữ 1 kênh Msg.
        let (stx, srx) = std::sync::mpsc::channel::<SseMsg>();
        let mtx = tx.clone();
        let mctx = ctx_handle.clone();
        std::thread::spawn(move || {
            while let Ok(m) = srx.recv() {
                if mtx.send(Msg::Sse(m)).is_err() {
                    break;
                }
                if let Ok(slot) = mctx.lock() {
                    if let Some(ctx) = slot.as_ref() {
                        ctx.request_repaint();
                    }
                }
            }
        });
        std::thread::spawn(move || {
            crate::sse::run_sse_loop(base, stop, stx, ctx_handle);
        });
        self.sse_state = ConnState::Reconnecting;
    }

    fn stop_sse(&mut self) {
        self.sse_stop.store(true, Ordering::Relaxed);
    }

    fn finish_tab_load(&mut self, failed: bool) {
        // Gộp các sự kiện tới nhanh hơn HTTP: vẫn hiện kết quả vừa về,
        // rồi mới tải bù qua cổng tự động 2 giây. Không lặp vô hạn khi
        // chỉ có lỗi, không có SSE mới: tải bù chỉ chạy khi còn dấu cần
        // tải tự động, và dấu đó chỉ được đặt bởi sự kiện/poll mới.
        let pending = self.finish_load(failed);
        // throttle-b: dirty-only (không qua note_auto_event) vẫn hợp nhất
        // thành dấu auto_pending để tải bù qua cổng 2 giây, thay vì bị
        // bỏ rơi như throttle-a. Đường lỗi: finish_load đã giữ dirty
        // (refreshing_dirty) và merge_dirty_follow_up không hợp nhất khi
        // failed nên không tự tạo vòng lặp khi thiếu SSE mới — trường
        // hợp pending-sau-lỗi được khóa bởi test.
        self.merge_dirty_follow_up(pending, failed);
        if self.handling_active_tab && self.live_on && !self.paused && self.can_reload_page() {
            self.try_dispatch_auto(self.active, Instant::now());
        }
    }

    fn refresh_background(&mut self) {
        if !self.live_on || self.paused {
            return;
        }
        let now = Instant::now();
        for idx in 0..self.tabs.len() {
            if idx != self.active && self.tabs[idx].background_due(now) {
                self.start_tab_load(idx, LoadKind::Background, now);
            }
        }
    }

    fn resume_live(&mut self, from_pause: bool) {
        if !self.live_on || self.paused {
            return;
        }
        if self.dirty {
            self.start_load();
        } else if from_pause {
            // Tiếp tục trên tab thường: giữ hành vi về trang 1 như trước.
            self.new_rows = 0;
            self.page = 1;
            self.start_load();
        }
        self.refresh_background();
    }

    fn toggle_pause(&mut self) {
        self.paused = !self.paused;
        if !self.paused {
            self.resume_live(true);
        }
    }

    /// sseins-a: đối chiếu API đúng MỘT LẦN cho tab đang mở sau khi SSE
    /// reconnect thành công sau một đợt mất kết nối. Đi qua cổng throttle
    /// 2 giây như đường fallback (`request_auto_reload`) — không đối chiếu
    /// định kỳ, không chồng lần tải đang bay. Chỉ chạy khi LIVE bật,
    /// không tạm dừng và tab đang mở ở trang 1 không ô tìm (đúng luật
    /// trang-1 của đường tự tải hiện hành); ngoài điều kiện thì bỏ qua
    /// (tải tay/poll hiện hành lo tiếp).
    fn reconcile_once_after_reconnect(&mut self) {
        if !self.live_on || self.paused {
            return;
        }
        if !self.tabs[self.active].can_reload_page() {
            return;
        }
        crate::log::line("sse reconnected after loss — one-shot reconcile via throttle gate");
        self.request_auto_reload(Instant::now());
    }

    fn handle_sse(&mut self, msg: SseMsg) {
        match msg {
            SseMsg::State(s) => {
                self.sse_state = s;
                match s {
                    ConnState::Reconnecting | ConnState::Lost => {
                        self.reconnect_tracker.note_down();
                    }
                    ConnState::Connected => {
                        // State(Connected) hiếm khi tới từ vòng lặp nối
                        // (chủ yếu qua Activity/Event) — vẫn ghi nhận.
                        if self.reconnect_tracker.note_live()
                            == ReconnectSignal::ReconnectedAfterLoss
                        {
                            self.reconcile_once_after_reconnect();
                        }
                    }
                }
            }
            SseMsg::Activity => {
                // Byte mới từ stream (kể cả keepalive) = stream còn sống:
                // làm mới mốc liveness và xoá trạng thái Mất kết nối.
                self.last_event_at = Some(Instant::now());
                self.sse_state = ConnState::Connected;
                if self.reconnect_tracker.note_live()
                    == ReconnectSignal::ReconnectedAfterLoss
                {
                    self.reconcile_once_after_reconnect();
                }
            }
            SseMsg::Event(ev) => {
                self.last_event_at = Some(Instant::now());
                self.sse_state = ConnState::Connected;
                if self.reconnect_tracker.note_live()
                    == ReconnectSignal::ReconnectedAfterLoss
                {
                    self.reconcile_once_after_reconnect();
                }
                match ev {
                    SseEvent::Connected => {}
                    SseEvent::SnapshotReloaded => {}
                    SseEvent::RoutingCommitted { routing_version } => {
                        if !routing_version.is_null() {
                            self.sse_routing_version = Some(routing_version);
                        }
                    }
                    SseEvent::RequestLogged(item) => {
                        // Bundle v0.8.25: chuan hoa truong phang tu `request`/
                        // `prompt`/`session` truoc moi quyet dinh - thieu
                        // bundle giu nguyen phang (fallback throttle).
                        let item = item.normalize_with_bundle();
                        // sseins-a — tab nền: payload đủ + khớp chắc chắn +
                        // đã load trang 1 -> chèn dòng tại chỗ và giữ badge
                        // lỗi chưa xem; dirty KHÔNG đặt thêm cho sự kiện
                        // đã chèn (dòng đã tươi — giữ unseen/dirty semantics
                        // hiện có cho các sự kiện không chèn được). Không
                        // khớp / chưa load trang 1 / payload thiếu -> như cũ.
                        let page_size_now = self.page_size;
                        for (idx, tab) in self.tabs.iter_mut().enumerate() {
                            if idx == self.active {
                                continue;
                            }
                            let inserted_bg = self.live_on
                                && !self.paused
                                && match tab.mode {
                                    ViewMode::Requests => {
                                        tab.try_insert_live_background(&item, page_size_now)
                                    }
                                    ViewMode::Turns => {
                                        tab.try_insert_live_turn_background(&item, page_size_now)
                                    }
                                };
                            if inserted_bg {
                                tab.count_unseen_error(&item);
                            } else {
                                tab.record_background(&item, self.live_on, self.paused);
                            }
                        }
                        self.refresh_background();
                        if item.effective_outcome() == "final_error" {
                            self.unseen_errors += 1;
                            // Log chẩn đoán (v0.1.13): final_error qua SSE
                            // rất thưa (~1% traffic) nên ghi lại được —
                            // lần sau có phàn nàn "không thấy toast" là
                            // nhìn log biết ngay event có tới hay không.
                            crate::log::line(&format!(
                                "sse final_error {} (live={} toast_setting={})",
                                item.request_id, self.live_on, self.cfg.toast_on_final_error
                            ));
                            if self.live_on && self.cfg.toast_on_final_error {
                                self.feed_toast(item.clone());
                            }
                        }
                        // Làm mới dữ liệu theo §8: LIVE bật + không tạm dừng +
                        // trang 1 + không có ô tìm → tải lại trang 1; ngược
                        // lại chỉ tăng bộ đếm pill. throttle-a: Reload ở đây
                        // chỉ ĐÁNH DẤU cần tải tự động và qua cổng gộp 2 giây
                        // (try_dispatch_auto trong request_auto_reload), không
                        // bắn tải ngay theo từng sự kiện; MarkDirty giữ luật
                        // dirty cũ và cũng đánh dấu cần tải bù qua cổng.
                        match self.live_action(&item, true, self.live_on, self.paused) {
                            LiveAction::Insert => {
                                // sseins-a: chèn dòng vào đầu items, cắt đuôi
                                // theo page_size, total +1 — KHÔNG gọi API.
                                // Pill/dirty/selection giữ nguyên (try_insert_live
                                // không đụng selected/selected_id/panel).
                                let ps = self.page_size;
                                let active_mode = self.tabs[self.active].mode;
                                let inserted = match active_mode {
                                    ViewMode::Requests => {
                                        self.tabs[self.active].try_insert_live(&item, ps)
                                    }
                                    ViewMode::Turns => {
                                        self.tabs[self.active].try_insert_live_turn(&item, ps)
                                    }
                                };
                                if !inserted {
                                    // Race hiếm (trùng/không khớp sau khi
                                    // live_action đã xét): về đường fallback.
                                    self.request_auto_reload(Instant::now());
                                }
                            }
                            LiveAction::MarkDirty => {
                                self.dirty = true;
                                self.tabs[self.active].note_auto_event();
                            }
                            LiveAction::Reload => self.request_auto_reload(Instant::now()),
                            LiveAction::Pill => self.new_rows += 1,
                            LiveAction::Ignore => {}
                        }
                    }
                }
            }
        }
    }

    /// Nạp 1 final_error vào bộ gộp toast — dùng chung cho đường SSE
    /// (chính) và đường diff lần tải (dự phòng). toasted_ids chống
    /// trùng giữa hai đường.
    fn feed_toast(&mut self, item: crate::models::RequestLoggedEvent) {
        if self.toasted_ids.contains(&item.request_id) {
            return;
        }
        match self.grouper.feed(item.clone(), Instant::now()) {
            Some(ToastAction::Single(it)) => {
                self.toasted_ids.insert(it.request_id.clone());
                let title = crate::toast::toast_title(&it);
                let hops = badge::parse_hops(&it.path_summary, true);
                self.push_toast(
                    title,
                    badge::path_display(&hops),
                    Some(it.request_id.clone()),
                );
                crate::log::line(&format!("toast: single {}", it.request_id));
            }
            Some(ToastAction::Summary(n)) => {
                self.toasted_ids.insert(item.request_id.clone());
                self.push_toast(
                    "Nhiều request lỗi cuối".to_string(),
                    format!("{n} request lỗi cuối trong 30 giây gần nhất"),
                    None,
                );
                crate::log::line(&format!("toast: summary {n}"));
            }
            None => {}
        }
        if self.toasted_ids.len() > 1000 {
            self.toasted_ids.clear();
        }
    }

    fn push_toast(&mut self, title: String, body: String, request_id: Option<String>) {
        let id = self.next_toast_id;
        self.next_toast_id += 1;
        self.toasts.push(ToastCard { id, title, body, request_id, created: Instant::now() });
        // Chống tràn: giữ tối đa 4 toast, bỏ cũ nhất.
        while self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    fn conn_state_display(&self) -> ConnState {
        crate::sse::derive_state(self.last_event_at, Instant::now(), self.sse_state)
    }

    // ---------- Chi tiết ----------

    fn select_request(&mut self, index: usize, open: bool) {
        let Some(row) = self.items.get(index) else { return };
        let id = row.request_id.clone();
        self.selected = Some(index);
        self.selected_id = Some(id.clone());
        if open || self.panel.as_ref().is_some_and(|p| p.id != id) {
            self.open_detail(&id);
        }
    }

    fn reconcile_selection(&mut self) {
        if self.mode != ViewMode::Requests {
            return;
        }
        let selection = resolve_selection(
            self.cfg.selection_mode,
            &self.items,
            self.selected,
            self.selected_id.as_deref(),
            self.panel.as_ref().map(|p| p.id.as_str()),
        );
        self.selected = selection.index;
        if selection.reload_panel {
            if let Some(id) = &selection.id {
                // Cập nhật tự động không đánh dấu đã xem lỗi ở tab nền.
                self.load_detail(id);
            }
        }
        self.selected_id = selection.id;
    }

    fn open_detail(&mut self, id: &str) {
        self.unseen_errors = 0;
        self.load_detail(id);
    }

    fn load_detail(&mut self, id: &str) {
        self.panel = Some(DetailPanel {
            id: id.to_string(),
            detail: None,
            raw_json: String::new(),
            diag: None,
            diag_failed: false,
            diag_loading: true,
            tag_input: String::new(),
            tag_error: None,
        });
        self.pending_diag = None;
        let tab_uid = self.uid;
        // A4 + A5 song song (2 thread), đúng Promise.allSettled của Web UI.
        let tx = self.tx.clone();
        let base = self.cfg.base_url.clone();
        let ctx_handle = self.ctx_handle.clone();
        let id_owned = id.to_string();
        let id2 = id.to_string();
        std::thread::spawn(move || {
            let result = match ApiClient::new(&base) {
                Ok(c) => c.request_detail_raw(&id_owned),
                Err(e) => Err(e),
            };
            let _ = tx.send(Msg::Detail { tab: tab_uid, id: id_owned, result });
            if let Ok(slot) = ctx_handle.lock() {
                if let Some(ctx) = slot.as_ref() {
                    ctx.request_repaint();
                }
            }
        });
        let tx2 = self.tx.clone();
        let base2 = self.cfg.base_url.clone();
        let ctx2 = self.ctx_handle.clone();
        std::thread::spawn(move || {
            let result = match ApiClient::new(&base2) {
                Ok(c) => c.request_diagnostics(&id2),
                Err(e) => Err(e),
            };
            let _ = tx2.send(Msg::Diagnostics { tab: tab_uid, id: id2, result });
            if let Ok(slot) = ctx2.lock() {
                if let Some(ctx) = slot.as_ref() {
                    ctx.request_repaint();
                }
            }
        });
    }

    fn refresh_detail(&mut self, id: &str) {
        // Sau khi gắn/gỡ tag: tải lại chi tiết (giữ panel đang mở).
        if let Some(p) = &mut self.panel {
            p.diag_loading = true;
        }
        let tab_uid = self.uid;
        let tx = self.tx.clone();
        let base = self.cfg.base_url.clone();
        let ctx_handle = self.ctx_handle.clone();
        let id_owned = id.to_string();
        let id2 = id.to_string();
        std::thread::spawn(move || {
            let result = match ApiClient::new(&base) {
                Ok(c) => c.request_detail_raw(&id_owned),
                Err(e) => Err(e),
            };
            let _ = tx.send(Msg::Detail { tab: tab_uid, id: id_owned, result });
            if let Ok(slot) = ctx_handle.lock() {
                if let Some(ctx) = slot.as_ref() {
                    ctx.request_repaint();
                }
            }
        });
        let tx2 = self.tx.clone();
        let base2 = self.cfg.base_url.clone();
        let ctx2 = self.ctx_handle.clone();
        std::thread::spawn(move || {
            let result = match ApiClient::new(&base2) {
                Ok(c) => c.request_diagnostics(&id2),
                Err(e) => Err(e),
            };
            let _ = tx2.send(Msg::Diagnostics { tab: tab_uid, id: id2, result });
            if let Ok(slot) = ctx2.lock() {
                if let Some(ctx) = slot.as_ref() {
                    ctx.request_repaint();
                }
            }
        });
    }

    fn tag_op(&mut self, id: &str, tag: &str, add: bool) {
        let tx = self.tx.clone();
        let base = self.cfg.base_url.clone();
        let ctx_handle = self.ctx_handle.clone();
        let (id_owned, tag_owned) = (id.to_string(), tag.to_string());
        std::thread::spawn(move || {
            let result = match ApiClient::new(&base) {
                Ok(c) => {
                    if add {
                        c.add_tag(&id_owned, &tag_owned)
                    } else {
                        c.remove_tag(&id_owned, &tag_owned)
                    }
                }
                Err(e) => Err(e),
            };
            let _ = tx.send(Msg::TagOp { id: id_owned, result });
            if let Ok(slot) = ctx_handle.lock() {
                if let Some(ctx) = slot.as_ref() {
                    ctx.request_repaint();
                }
            }
        });
    }

    // ---------- Lượt ----------

    fn load_turn_children(&mut self, turn: &LogTurnItem, offset: i64) {
        let key = turn_key(turn);
        let entry = self.turn_children.entry(key.clone()).or_insert(TurnChildren {
            items: Vec::new(),
            total: turn.request_count,
            loading: false,
            error: None,
        });
        if entry.loading {
            return;
        }
        entry.loading = true;
        entry.error = None;
        let tab_uid = self.uid;
        let tx = self.tx.clone();
        let base = self.cfg.base_url.clone();
        let ctx_handle = self.ctx_handle.clone();
        let (sid, tid) = (turn.session_id.clone(), turn.turn_id.clone());
        std::thread::spawn(move || {
            let result = match ApiClient::new(&base) {
                Ok(c) => c.turn_requests(&sid, &tid, offset, 10),
                Err(e) => Err(e),
            };
            let _ = tx.send(Msg::TurnChildren { tab: tab_uid, key, offset, result });
            if let Ok(slot) = ctx_handle.lock() {
                if let Some(ctx) = slot.as_ref() {
                    ctx.request_repaint();
                }
            }
        });
    }

    // ---------- Export ----------

    fn start_export(&mut self, format: &str) {
        if self.exporting {
            return;
        }
        if self.client_ids.len() > 1 {
            self.export_note = Some("Xuất file chỉ hỗ trợ một Client hoặc Tất cả (bỏ chọn hết).".into());
            return;
        }
        self.exporting = true;
        self.export_note = None;
        let tab_uid = self.uid;
        let tx = self.tx.clone();
        let base = self.cfg.base_url.clone();
        let ctx_handle = self.ctx_handle.clone();
        let query = self.query();
        let view = match self.mode {
            ViewMode::Requests => "requests",
            ViewMode::Turns => "turns",
        }
        .to_string();
        let fmt_owned = format.to_string();
        std::thread::spawn(move || {
            let result = match ApiClient::new(&base) {
                Ok(c) => c.export(&fmt_owned, &view, &query),
                Err(e) => Err(e),
            };
            let _ = tx.send(Msg::Export { tab: tab_uid, format: fmt_owned, result });
            if let Ok(slot) = ctx_handle.lock() {
                if let Some(ctx) = slot.as_ref() {
                    ctx.request_repaint();
                }
            }
        });
    }

    fn save_export(&mut self, format: &str, bytes: &[u8]) {
        // Không có native save-dialog trong môi trường build này (rfd không
        // build được — xem Cargo.toml): lưu vào <config>/exports/ + hiện
        // đường dẫn (đúng phương án dự phòng của SPEC §3.2 A10).
        let ext = match format {
            "csv" => "csv",
            "json" => "json",
            _ => "jsonl",
        };
        let view = match self.mode {
            ViewMode::Requests => "requests",
            ViewMode::Turns => "turns",
        };
        let dir = crate::config::exports_dir();
        let name = format!("nh-logs-{view}-{}.{ext}", now_epoch() as i64);
        let path = dir.join(&name);
        let note = match std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&path, bytes)) {
            Ok(_) => format!(
                "Đã lưu {} ({} dòng byte) vào {}",
                name,
                format::format_number(bytes.len() as i64),
                path.display()
            ),
            Err(e) => format!("Lưu file xuất thất bại: {e}"),
        };
        self.export_note = Some(note);
    }

    fn set_mode(&mut self, mode: ViewMode) {
        if self.mode != mode {
            self.mode = mode;
            self.state_dirty = true;
            self.apply_filter_change();
        }
    }

    // ---------- Tab (v0.1.22) ----------

    /// Khôi phục panel chi tiết + lượt mở rộng đã nhớ của tab (state
    /// bền qua lần mở app) — chạy sau lần tải đầu của tab.
    fn restore_tab_state(&mut self) {
        if self.panel.is_none() && !self.restore_panel_id.is_empty() {
            let id = self.restore_panel_id.clone();
            self.restore_panel_id = String::new();
            self.load_detail(&id);
        }
        if self.expanded_turn.is_none() {
            if let Some((sid, tid)) = self.restore_expanded.take() {
                if let Some(turn) = self
                    .turns
                    .iter()
                    .find(|t| t.session_id == sid && t.turn_id == tid)
                    .cloned()
                {
                    self.expanded_turn = Some(turn_key(&turn));
                    if !self.turn_children.contains_key(&turn_key(&turn)) {
                        self.load_turn_children(&turn, 0);
                    }
                }
            }
        }
    }

    fn switch_tab(&mut self, idx: usize) {
        if idx >= self.tabs.len() || idx == self.active {
            return;
        }
        self.active = idx;
        self.renaming = None;
        self.state_dirty = true;
        self.activate_tab();
    }

    fn activate_tab(&mut self) {
        let running = self.live_on && !self.paused;
        if self.activate(running) {
            self.start_load();
        }
    }

    /// Tab mới sao chép bộ lọc của tab hiện tại (nút + / Ctrl+T).
    fn new_tab(&mut self) {
        let uid = self.next_tab_uid;
        self.next_tab_uid += 1;
        let tab = self.tabs[self.active].clone_filters(uid);
        self.tabs.insert(self.active + 1, tab);
        self.active += 1;
        self.renaming = None;
        self.state_dirty = true;
        self.start_load();
    }

    fn close_tab(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        self.tabs.remove(idx);
        self.renaming = None;
        if self.tabs.is_empty() {
            let uid = self.next_tab_uid;
            self.next_tab_uid += 1;
            self.tabs.push(Tab::blank(uid));
            self.active = 0;
            self.start_load();
        } else if idx < self.active {
            self.active -= 1;
        } else if idx == self.active {
            self.active = idx.min(self.tabs.len() - 1);
            self.activate_tab();
        }
        self.state_dirty = true;
    }

    /// Ghi nhớ client đã thấy (id + tên hiển thị) cho dropdown lọc
    /// Client theo tên — chủ không phải gõ mã nội bộ nữa.
    fn note_clients<'a>(&mut self, pairs: impl Iterator<Item = (&'a str, &'a str)>) {
        for (id, label) in pairs {
            if id.is_empty() {
                continue;
            }
            let label = if label.is_empty() { id } else { label };
            match self.cfg.known_clients.iter_mut().find(|(k, _)| k == id) {
                Some(slot) => {
                    if slot.1 != label && (label != id || slot.1.is_empty()) {
                        slot.1 = label.to_string();
                        self.state_dirty = true;
                    }
                }
                None => {
                    self.cfg.known_clients.push((id.to_string(), label.to_string()));
                    self.state_dirty = true;
                }
            }
        }
    }
}

fn variant_colors(v: BadgeVariant, dark: bool) -> (Color32, Color32) {
    // (nền, chữ) — port tokens.css SPEC §11
    match (v, dark) {
        (BadgeVariant::Error, false) => (Color32::from_rgb(0xFE, 0xF2, 0xF2), Color32::from_rgb(0xB9, 0x1C, 0x1C)),
        (BadgeVariant::Error, true) => (Color32::from_rgb(0x2A, 0x12, 0x15), Color32::from_rgb(0xF8, 0x71, 0x71)),
        (BadgeVariant::Warning, false) => (Color32::from_rgb(0xFF, 0xFB, 0xEB), Color32::from_rgb(0x92, 0x40, 0x0E)),
        (BadgeVariant::Warning, true) => (Color32::from_rgb(0x2A, 0x1F, 0x08), Color32::from_rgb(0xFC, 0xD3, 0x4D)),
        (BadgeVariant::Info, false) => (Color32::from_rgb(0xEF, 0xF6, 0xFF), Color32::from_rgb(0x1E, 0x40, 0xAF)),
        (BadgeVariant::Info, true) => (Color32::from_rgb(0x0B, 0x1E, 0x3A), Color32::from_rgb(0x93, 0xC5, 0xFD)),
        (BadgeVariant::Success, false) => (Color32::from_rgb(0xEC, 0xFD, 0xF5), Color32::from_rgb(0x04, 0x78, 0x57)),
        (BadgeVariant::Success, true) => (Color32::from_rgb(0x05, 0x2E, 0x22), Color32::from_rgb(0x34, 0xD3, 0x99)),
        (BadgeVariant::Neutral, _) => (Color32::from_rgb(0xF1, 0xF5, 0xF9), Color32::from_rgb(0x47, 0x55, 0x69)),
    }
}

/// Chiều cao badge cố định — LUÔN lọt trong hàng 25px, không bao giờ đè
/// lên hàng trên/dưới (v0.1.7: bản cũ dùng Frame + Label, nhãn dài bị
/// wrap 2 dòng làm badge phình cao hơn hàng, tràn sơn cả 2 phía).
pub const BADGE_H: f32 = 19.0;

/// Vẽ badge bằng painter với kích thước đo trước: cao đúng BADGE_H,
/// rộng = chữ + 12px đệm. Không wrap, không tràn.
fn badge_paint(ui: &mut egui::Ui, label: &str, bg: Color32, fg: Color32, title: &str) {
    let font = egui::FontId::proportional(12.0);
    let text_w = ui.fonts(|f| f.layout_no_wrap(label.to_string(), font.clone(), fg).size().x);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(text_w + 12.0, BADGE_H), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, egui::Rounding::same(4.0), bg);
    painter.text(rect.center(), egui::Align2::CENTER_CENTER, label, font, fg);
    if !title.is_empty() {
        resp.on_hover_text(title);
    }
}

/// Vẽ badge tại điểm neo trái-giữa cho trước, trả bề rộng đã dùng.
/// Dùng cho bảng vẽ tay (render_table) — badge nằm đúng tọa độ lưới,
/// không qua layout.
fn badge_paint_at(painter: &egui::Painter, ui: &egui::Ui, left_center: egui::Pos2, label: &str, bg: Color32, fg: Color32) -> f32 {
    let font = egui::FontId::proportional(12.0);
    let w = ui.fonts(|f| f.layout_no_wrap(label.to_string(), font.clone(), fg).size().x) + 12.0;
    let rect = egui::Rect::from_min_size(
        egui::pos2(left_center.x, left_center.y - BADGE_H / 2.0),
        egui::vec2(w, BADGE_H),
    );
    painter.rect_filled(rect, egui::Rounding::same(4.0), bg);
    painter.text(rect.center(), egui::Align2::CENTER_CENTER, label, font, fg);
    w
}

/// Bề rộng badge sẽ chiếm (để cột Đường đi chừa chỗ theo số đo thật,
/// không ước lượng mò như bản cũ).
fn badge_width(ui: &egui::Ui, label: &str) -> f32 {
    let font = egui::FontId::proportional(12.0);
    ui.fonts(|f| f.layout_no_wrap(label.to_string(), font, Color32::BLACK).size().x) + 12.0
}

/// Cắt chuỗi theo bề rộng pixel đo thật (thêm "…" ở cuối) — thay phép
/// chia 6.4px/ký tự của bản cũ vốn sai lệch theo từng chuỗi, làm chữ
/// tràn sang cột bên cạnh.
fn elide_to_width(ui: &egui::Ui, text: &str, font: egui::FontId, max_w: f32) -> String {
    let w = |s: &str| ui.fonts(|f| f.layout_no_wrap(s.to_string(), font.clone(), Color32::BLACK).size().x);
    if w(text) <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi + 1) / 2;
        let cand: String = chars.iter().take(mid).collect::<String>() + "…";
        if w(&cand) <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars.iter().take(lo).collect::<String>() + "…"
}

fn badge_ui(ui: &mut egui::Ui, label: &str, variant: BadgeVariant, title: &str) {
    let dark = ui.visuals().dark_mode;
    let (bg, fg) = variant_colors(variant, dark);
    badge_paint(ui, label, bg, fg, title);
}

/// Chip tag có màu theo bảng 8 màu cố định (SPEC §6.5 — backend trả color_index
/// qua thứ tự; ở đây suy từ hash ký tự để ổn định giữa các lần chạy).
fn tag_chip_colors(tag: &str, dark: bool) -> (Color32, Color32) {
    const LIGHT: [(u8, u8, u8); 8] = [
        (0xEF, 0xF6, 0xFF), (0xEC, 0xFD, 0xF5), (0xFF, 0xFB, 0xEB), (0xFE, 0xF2, 0xF2),
        (0xED, 0xE9, 0xFE), (0xFC, 0xE7, 0xF3), (0xF0, 0xFD, 0xFA), (0xF1, 0xF5, 0xF9),
    ];
    const DARK: [(u8, u8, u8); 8] = [
        (0x0B, 0x1E, 0x3A), (0x05, 0x2E, 0x22), (0x2A, 0x1F, 0x08), (0x2A, 0x12, 0x15),
        (0x2E, 0x10, 0x65), (0x50, 0x07, 0x24), (0x0B, 0x24, 0x22), (0x1E, 0x29, 0x3B),
    ];
    let idx = tag.bytes().fold(0usize, |a, b| (a * 31 + b as usize) % 8);
    let bg = if dark { DARK[idx] } else { LIGHT[idx] };
    (Color32::from_rgb(bg.0, bg.1, bg.2), if dark { Color32::from_rgb(0xCB, 0xD5, 0xE1) } else { Color32::from_rgb(0x33, 0x41, 0x55) })
}

fn chain_colors(v: ChainVariant, dark: bool) -> (Color32, Color32) {
    // SPEC §11: nền/chữ theo loại (light | dark)
    match (v, dark) {
        (ChainVariant::Text, false) => (Color32::from_rgb(0xDB, 0xEA, 0xFE), Color32::from_rgb(0x1D, 0x4E, 0xD8)),
        (ChainVariant::Text, true) => (Color32::from_rgb(0x17, 0x25, 0x54), Color32::from_rgb(0x93, 0xC5, 0xFD)),
        (ChainVariant::Vision, false) => (Color32::from_rgb(0xED, 0xE9, 0xFE), Color32::from_rgb(0x6D, 0x28, 0xD9)),
        (ChainVariant::Vision, true) => (Color32::from_rgb(0x2E, 0x10, 0x65), Color32::from_rgb(0xC4, 0xB5, 0xFD)),
        (ChainVariant::Image, false) => (Color32::from_rgb(0xFC, 0xE7, 0xF3), Color32::from_rgb(0xBE, 0x18, 0x5D)),
        (ChainVariant::Image, true) => (Color32::from_rgb(0x50, 0x07, 0x24), Color32::from_rgb(0xF9, 0xA8, 0xD4)),
        (ChainVariant::Video, false) => (Color32::from_rgb(0xFE, 0xF3, 0xC7), Color32::from_rgb(0xB4, 0x53, 0x09)),
        (ChainVariant::Video, true) => (Color32::from_rgb(0x45, 0x1A, 0x03), Color32::from_rgb(0xFC, 0xD3, 0x4D)),
    }
}

fn chain_badge(ui: &mut egui::Ui, request_type: &str) {
    let dark = ui.visuals().dark_mode;
    let v = badge::chain_variant(request_type);
    let (bg, fg) = chain_colors(v, dark);
    badge_paint(ui, badge::chain_label(request_type), bg, fg, "");
}

/// Rút gọn giao thức kiểu shortProto của format-vi.ts (bản đơn giản từ M1).
fn short_proto(proto: Option<&str>) -> String {
    let k = proto.unwrap_or("").trim().to_lowercase();
    match k.as_str() {
        "" => String::new(),
        "openai" | "openai_chat" => "OAI".into(),
        "openai_responses" => "RESP".into(),
        "anthropic" | "anthropic_messages" => "ANT".into(),
        "gemini" | "gemini_v1beta" => "GEM".into(),
        other => other.chars().take(4).collect::<String>().to_uppercase(),
    }
}

fn proto_badge_label(item: &LogRequestItem) -> Option<String> {
    let s = short_proto(item.src_proto.as_deref());
    let d = short_proto(item.protocol.as_deref());
    if s.is_empty() && d.is_empty() {
        None
    } else if !s.is_empty() && !d.is_empty() {
        Some(if s == d { s } else { format!("{s}→{d}") })
    } else if !s.is_empty() {
        Some(format!("{s}→—"))
    } else {
        Some(format!("→{d}"))
    }
}

fn proto_badge_label_turn(t: &LogTurnItem) -> Option<String> {
    let s = short_proto(t.src_proto.as_deref());
    let d = short_proto(t.protocol.as_deref());
    if s.is_empty() && d.is_empty() {
        None
    } else if !s.is_empty() && !d.is_empty() {
        Some(if s == d { s } else { format!("{s}→{d}") })
    } else if !s.is_empty() {
        Some(format!("{s}→—"))
    } else {
        Some(format!("→{d}"))
    }
}

/// Chuỗi "lỗi đầy đủ" cho nút sao chép §6.6: attempt cuối + final_error_message.
fn full_error_text(item: &LogRequestItem) -> String {
    let mut lines = Vec::new();
    if let Some(a) = item.attempts.last() {
        lines.push(format!(
            "Attempt #{} · leg {} · HTTP {} · {}",
            a.attempt_no,
            a.leg_id,
            a.status_code.map(|s| s.to_string()).unwrap_or_else(|| "—".into()),
            a.error_class.clone().unwrap_or_default()
        ));
        if let Some(m) = &a.error_message {
            if !m.is_empty() {
                lines.push(m.clone());
            }
        }
    }
    if !item.final_error_message.is_empty() {
        lines.push(item.final_error_message.clone());
    }
    lines.join("\n")
}

impl NhLogsApp {
    /// v0.1.9 — đồng bộ state cần nhớ xuống cfg + ghi file (gộp, tối đa
    /// 1 lần / 2 giây): bộ lọc nâng cao, outcome (gồm "Chỉ lỗi"), triage,
    /// LIVE và hình học cửa sổ. So sánh snapshot mỗi frame rẻ hơn gắn
    /// save vào từng handler và không sót đường thay đổi nào (kể cả hành
    /// động từ tray). reset_filters cũng đi qua đường này nên trạng thái
    /// sau reset được nhớ như mọi thay đổi khác.
    fn sync_persisted_state(&mut self, ctx: &egui::Context) {
        {
            let tabs_cfg: Vec<crate::config::TabCfg> =
                self.tabs.iter().map(|t| t.to_cfg()).collect();
            if self.cfg.tabs != tabs_cfg {
                self.cfg.tabs = tabs_cfg;
                self.state_dirty = true;
            }
            if self.cfg.active_tab != self.active {
                self.cfg.active_tab = self.active;
                self.state_dirty = true;
            }
            // Trường đơn cũ giữ khớp tab đang mở để hạ cấp bản cũ không mất lọc.
            let cur = self.tabs[self.active].to_cfg();
            let c = &mut self.cfg;
            c.view_mode = cur.view_mode;
            c.outcome = cur.outcome;
            c.leg_id = cur.leg_id;
            c.cache_status = cur.cache_status;
            c.request_type = cur.request_type;
            c.client_id = cur.client_ids.first().cloned().unwrap_or_default();
            c.error_class = cur.error_class;
            c.tag_filter = cur.tag_filter;
            c.since_preset = cur.since_preset;
            c.triage = cur.triage;
            if c.live_on != self.live_on { c.live_on = self.live_on; self.state_dirty = true; }
            if c.mini_mode != self.mini_mode { c.mini_mode = self.mini_mode; self.state_dirty = true; }
        }
        let (pos, size) = if self.offscreen_start {
            (None, None) // đang ở trạng thái sinh 1×1 ngoài màn hình — không ghi
        } else {
            ctx.input(|i| {
                let v = i.viewport();
                (v.outer_rect.map(|r| r.min), v.inner_rect.map(|r| r.size()))
            })
        };
        if let (Some(p), Some(s)) = (pos, size) {
            if s.x >= 800.0 && s.y >= 500.0 {
                let c = &mut self.cfg;
                let upd = |old: Option<f32>, new: f32| old.map(|o| (o - new).abs() > 1.0).unwrap_or(true);
                if upd(c.win_x, p.x) || upd(c.win_y, p.y) || upd(c.win_w, s.x) || upd(c.win_h, s.y) {
                    c.win_x = Some(p.x);
                    c.win_y = Some(p.y);
                    c.win_w = Some(s.x);
                    c.win_h = Some(s.y);
                    self.state_dirty = true;
                }
            }
        }
        if self.state_dirty && self.last_state_save.elapsed() >= Duration::from_millis(500) {
            let _ = crate::config::save(&self.cfg);
            self.state_dirty = false;
            self.last_state_save = Instant::now();
        }
    }
}

impl eframe::App for NhLogsApp {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Ghi nốt state trước khi thoát (đường thoát bình thường; đường
        // Quit từ tray đi qua process::exit nên trông vào bản ghi gộp 2s).
        let _ = crate::config::save(&self.cfg);
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // gắn Context vào handle để thread nền đánh thức UI khi có dữ liệu
        {
            let mut slot = self.ctx_handle.lock().unwrap();
            if slot.is_none() {
                *slot = Some(ctx.clone());
            }
        }
        self.sync_persisted_state(ctx);
        // v0.1.16: frame đầu — dọn exe cũ còn sót sau cập nhật +
        // kiểm tra bản mới lặng lẽ (chỉ nổi nút khi có bản mới).
        if !self.update_checked_once {
            self.update_checked_once = true;
            self.saved_github_token = self.cfg.github_token.clone();
            self.saved_translate_cfg = (
                self.cfg.translate_provider.clone(),
                self.cfg.translate_ai_url.clone(),
                self.cfg.translate_ai_key.clone(),
                self.cfg.translate_ai_model.clone(),
                self.cfg.translate_ai_protocol.clone(),
            );
            crate::update::cleanup_old();
            self.start_update_check(true);
        }
        // theme: áp 1 lần ở frame đầu (auto/light/dark — SPEC §10/D7)
        if !self.theme_applied {
            self.theme_applied = true;
            apply_visuals(ctx);
            ctx.set_theme(match self.cfg.theme.as_str() {
                "light" => egui::ThemePreference::Light,
                "dark" => egui::ThemePreference::Dark,
                _ => egui::ThemePreference::System,
            });
            if self.cfg.start_in_tray && !self.started_hidden {
                self.started_hidden = true;
                if self.tray.is_some() {
                    // cửa sổ đã tạo ẩn sẵn từ main.rs (with_visible(false))
                    // nên chỉ cần ghi trạng thái, không còn chớp frame đầu.
                    self.window_hidden = true;
                    crate::log::line("window hidden (start_in_tray)");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                } else {
                    // start_in_tray nhưng tray dựng hỏng: cửa sổ đang ẩn
                    // theo builder — hiện lại ngay, không kẹt người dùng.
                    crate::log::line("start_in_tray but NO tray -> show window");
                    if self.mini_mode {
                        self.mini_applied = true;
                        self.apply_mini_size(ctx);
                        crate::tray::set_window_opacity(0.65);
                    } else {
                        self.restore_geometry_cmds(ctx);
                    }
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                }
            }
        }
        // v0.1.13: khôi phục chế độ thu nhỏ đã nhớ từ lần chạy trước
        // (áp cỡ + opacity một lần ở frame đầu).
        if self.mini_mode && !self.mini_applied {
            self.mini_applied = true;
            self.apply_mini_size(ctx);
            crate::tray::set_window_opacity(0.65);
            crate::log::line("mini mode restored from config");
        }
        // Đóng cửa sổ = thu xuống tray CHỈ khi tray dựng thành công và
        // không phải đang thoát thật (SPEC §5). Tray hỏng/không có → đóng
        // là thoát như bình thường, không bao giờ nhốt người dùng.
        // v0.1.10: đường CHÍNH là subclass Win32 chặn WM_CLOSE (tray.rs);
        // handler egui này giữ làm dự phòng — trên Windows WM_CLOSE bị
        // subclass nuốt trước nên close_requested thường không bao giờ
        // bật nữa.
        if ctx.input(|i| i.viewport().close_requested()) && self.tray.is_some() && !self.quitting {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            // v0.1.15: ẩn bằng Win32 thô là đường chính — lệnh
            // Visible(false) của egui bị winit nuốt khi cache cờ
            // VISIBLE của nó lệch thực tế (cửa sổ hiện bằng
            // ShowWindow thô ở tray Show nên cache vẫn "ẩn", diff
            // rỗng → không SW_HIDE; gốc rễ đã đọc từ source winit
            // 0.30.13 window_state.rs). Vẫn gửi Visible(false) để
            // cache khớp trạng thái ẩn sau khi đã ẩn thô.
            crate::tray::hide_main_window();
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            self.window_hidden = true;
            crate::log::line("window hidden (close -> tray)");
        }
        // Đang ẩn xuống tray: tự hẹn frame kế sau 400ms để update() còn
        // chạy mà rút sự kiện tray — không trông cậy duy nhất vào
        // request_repaint từ thread pump (v0.1.4).
        if self.window_hidden {
            ctx.request_repaint_after(Duration::from_millis(400));
        }
        // Hành động từ tray — HAI đường (v0.1.4): (1) pump thread gửi qua
        // mpsc + request_repaint; (2) rút trực tiếp receiver tray-icon
        // ngay trong update(). Hai đường cạnh tranh trên cùng một kênh
        // crossbeam nên mỗi sự kiện chỉ được xử lý đúng một lần; một
        // đường chết thì đường còn lại vẫn cứu được.
        let mut tray_actions: Vec<TrayAction> = match &self.tray_rx {
            Some(rx) => {
                let mut v = Vec::new();
                while let Ok(a) = rx.try_recv() {
                    v.push(a);
                }
                v
            }
            None => Vec::new(),
        };
        if self.tray.is_some() {
            tray_actions.extend(crate::tray::poll_direct());
        }
        for action in tray_actions {
            crate::log::line(&format!("tray action {action:?}"));
            self.handle_tray_action(ctx, action);
        }

        // nhận kết quả từ thread nền — kết quả mang uid tab: tạm chuyển
        // active sang tab đó để handler cũ (Deref) áp đúng chỗ, xong
        // trả active về tab chủ đang xem. Tab đã đóng thì bỏ kết quả.
        while let Ok(msg) = self.rx.try_recv() {
            // throttle-a: một kết quả bảng về = một chỗ đồng thời được nhả,
            // kể cả khi kết quả bị bỏ ở các bước đối chiếu phía dưới.
            if matches!(msg, Msg::Logs { .. } | Msg::Turns { .. }) {
                self.in_flight_loads = self.in_flight_loads.saturating_sub(1);
            }
            // Bỏ phản hồi về muộn khi tab đã đổi tập client.
            if let Msg::Logs { tab, clients, .. } | Msg::Turns { tab, clients, .. } = &msg {
                if !self.tabs.iter().any(|t| t.uid == *tab && t.client_ids == *clients) {
                    continue;
                }
            }
            let target_uid = match &msg {
                Msg::Logs { tab, .. }
                | Msg::Facets { tab, .. }
                | Msg::Turns { tab, .. }
                | Msg::TurnChildren { tab, .. }
                | Msg::Detail { tab, .. }
                | Msg::Diagnostics { tab, .. }
                | Msg::Export { tab, .. } => Some(*tab),
                Msg::TagOp { id, .. } => self
                    .tabs
                    .iter()
                    .find(|t| t.panel.as_ref().map(|p| &p.id) == Some(id))
                    .map(|t| t.uid),
                _ => None,
            };
            let prev_active = self.active;
            if let Some(uid) = target_uid {
                match self.tabs.iter().position(|t| t.uid == uid) {
                    Some(idx) => {
                        // Bỏ cả bảng lẫn facets cũ nếu đã tải lại sau khi chuyển tab.
                        if let Msg::Logs { generation, .. } | Msg::Turns { generation, .. }
                            | Msg::Facets { generation, .. } = &msg
                        {
                            if *generation != self.tabs[idx].load_generation {
                                continue;
                            }
                        }
                        self.handling_active_tab = idx == prev_active;
                        self.active = idx;
                    }
                    None => continue,
                }
            } else {
                self.handling_active_tab = true;
            }
            match msg {
                Msg::Health(Ok(h)) => {
                    self.health = Some(h);
                    self.health_error = None;
                }
                Msg::Health(Err(e)) => {
                    self.health = None;
                    self.health_error = Some(e);
                }
                Msg::UpdateCheck(result) => {
                    let quiet = self.update_quiet;
                    self.update_quiet = false;
                    match result {
                        Ok(Some(info)) => {
                            crate::log::line(&format!("update: {} available", info.tag));
                            self.update_state = UpdateState::Available(info);
                        }
                        Ok(None) => {
                            self.update_state = if quiet {
                                UpdateState::Idle
                            } else {
                                UpdateState::UpToDate
                            };
                        }
                        Err(e) => {
                            crate::log::line(&format!("update check failed: {e}"));
                            self.update_state = if quiet {
                                UpdateState::Idle
                            } else {
                                UpdateState::Failed(e)
                            };
                        }
                    }
                }
                Msg::UpdateProgress(pct) => {
                    if matches!(self.update_state, UpdateState::Downloading(_)) {
                        self.update_state = UpdateState::Downloading(pct);
                    }
                }
                Msg::UpdateDownloaded(result) => match result {
                    Ok(path) => {
                        crate::log::line("update: downloaded, applying + restart");
                        if let Err(e) = crate::update::apply_and_restart(&path) {
                            crate::log::line(&format!("update apply failed: {e}"));
                            self.update_state = UpdateState::Failed(e);
                        }
                    }
                    Err(e) => {
                        crate::log::line(&format!("update download failed: {e}"));
                        self.update_state = UpdateState::Failed(e);
                    }
                },
                Msg::Translated { key, result } => {
                    let state = match result {
                        Ok(t) => TranslationState::Done(t),
                        Err(e) => {
                            crate::log::line(&format!("translate failed: {e}"));
                            TranslationState::Failed(e)
                        }
                    };
                    self.translations.insert(key, state);
                }
                Msg::Logs { result: Ok(res), .. } => {
                    self.total = res.total;
                    self.summary = res.summary;
                    // v0.1.13 — toast DỰ PHÒNG theo diff lần tải: đường
                    // SSE là đường chính, nhưng nếu event final_error
                    // không tới được app (payload lệch hoặc SSE đứt —
                    // poll dự phòng vẫn tải dữ liệu đều) thì request lỗi
                    // MỚI xuất hiện ở trang 1 vẫn phải nổ toast. Chủ báo
                    // 2026-12-09 22:30: có req lỗi mà không thấy toast.
                    if self.page == 1 {
                        if self.loaded_once
                            && self.handling_active_tab
                            && !self.suppress_diff_toast
                            && self.live_on
                            && self.cfg.toast_on_final_error
                        {
                            for it in &res.items {
                                if it.outcome_category == "final_error"
                                    && !self.seen_page_ids.contains(&it.request_id)
                                {
                                    self.feed_toast(crate::models::RequestLoggedEvent {
                                        request_id: it.request_id.clone(),
                                        outcome_category: it.outcome_category.clone(),
                                        client_id: it.client_id.clone(),
                                        client_label: it.client_label.clone(),
                                        model_id: it.model_id.clone(),
                                        timestamp: Some(it.timestamp),
                                        status_code: it.status_code,
                                        final_error_class: it.final_error_class.clone(),
                                        final_error_message: it.final_error_message.clone(),
                                        path_summary: it.path_summary.clone(),
                                        // sseins-a: mang thêm trường để event dựng từ item vẫn vẽ
                                        // được dòng/toast đầy đủ như đường SSE.
                                        session_id: it.session_id.clone(),
                                        turn_id: it.turn_id.clone(),
                                        leg_id: it.leg_id.clone(),
                                        request_type: it.request_type.clone(),
                                        src_proto: it.src_proto.clone(),
                                        protocol: it.protocol.clone(),
                                        input_tokens: Some(it.input_tokens),
                                        output_tokens: Some(it.output_tokens),
                                        cached_tokens: Some(it.cached_tokens),
                                        total_tokens: Some(it.total_tokens),
                                        cost_vnd: Some(it.cost_vnd),
                                        latency_ms: Some(it.latency_ms),
                                        warning_count: it.warning_count,
                                        drift_count: it.drift_count,
                                        tags: it.tags.clone(),
                                        limit_usage: it.limit_usage.clone(),
                                        trace_id: it.trace_id.clone(),
                                        ..Default::default()
                                        });
                                }
                            }
                        }
                        self.suppress_diff_toast = false;
                        self.seen_page_ids =
                            res.items.iter().map(|i| i.request_id.clone()).collect();
                    }
                    let pairs: Vec<(String, String)> = res
                        .items
                        .iter()
                        .map(|i| (i.client_id.clone(), i.client_label.clone()))
                        .collect();
                    self.note_clients(pairs.iter().map(|(a, b)| (a.as_str(), b.as_str())));
                    self.items = res.items;
                    self.reconcile_selection();
                    self.finish_tab_load(false);
                    self.restore_tab_state();
                }
                Msg::Logs { result: Err(e), .. } => {
                    self.error = Some(e);
                    self.finish_tab_load(true);
                }
                Msg::Turns { result: Ok(res), .. } => {
                    let pairs: Vec<(String, String)> = res
                        .items
                        .iter()
                        .map(|t| (t.client_id.clone(), t.client_label.clone()))
                        .collect();
                    self.note_clients(pairs.iter().map(|(a, b)| (a.as_str(), b.as_str())));
                    self.turns_total = res.total;
                    self.turns_summary = res.summary;
                    self.turns = res.items;
                    self.finish_tab_load(false);
                    self.restore_tab_state();
                }
                Msg::Turns { result: Err(e), .. } => {
                    self.error = Some(e);
                    self.finish_tab_load(true);
                }
                Msg::Facets { result: Ok(f), .. } => {
                    self.facets = Some(f);
                }
                Msg::Facets { result: Err(_), .. } => {
                    // facets hỏng không chặn bảng chính — chip tạm mất số đếm
                }
                Msg::TurnChildren { key, offset, result, .. } => {
                    if let Some(entry) = self.turn_children.get_mut(&key) {
                        entry.loading = false;
                        match result {
                            Ok(res) => {
                                if let Some(cnt) = res.turn_totals.cnt {
                                    entry.total = cnt;
                                }
                                if offset == 0 {
                                    entry.items = res.items;
                                } else {
                                    entry.items.extend(res.items);
                                }
                            }
                            Err(e) => entry.error = Some(e),
                        }
                    }
                }
                Msg::Detail { id, result, .. } => {
                    let matches = self.panel.as_ref().map(|p| p.id == id).unwrap_or(false);
                    if matches {
                        match result {
                            Ok((item, raw)) => {
                                // diagnostics về trước chi tiết thì dùng luôn
                                let pending = self.pending_diag.take();
                                let mut put_back = None;
                                if let Some(p) = &mut self.panel {
                                    p.detail = Some(item);
                                    p.raw_json = raw;
                                    if let Some((did, dres)) = pending {
                                        if did == id {
                                            match dres {
                                                Ok(d) => p.diag = Some(d),
                                                Err(_) => p.diag_failed = true,
                                            }
                                            p.diag_loading = false;
                                        } else {
                                            put_back = Some((did, dres));
                                        }
                                    }
                                }
                                if put_back.is_some() {
                                    self.pending_diag = put_back;
                                }
                            }
                            Err(e) => {
                                // A4 lỗi → không mở panel, báo lỗi (SPEC §6)
                                self.panel = None;
            self.restore_panel_id = String::new();
                                self.error = Some(format!("Không mở được chi tiết {id}: {e}"));
                            }
                        }
                    }
                }
                Msg::Diagnostics { id, result, .. } => {
                    let matches = self.panel.as_ref().map(|p| p.id == id).unwrap_or(false);
                    if matches {
                        if let Some(p) = &mut self.panel {
                            match result {
                                Ok(d) => p.diag = Some(d),
                                Err(_) => p.diag_failed = true,
                            }
                            p.diag_loading = false;
                        }
                    } else if self.panel.is_none() {
                        self.pending_diag = Some((id, result));
                    }
                }
                Msg::Clients(pairs) => {
                    self.note_clients(pairs.iter().map(|(id, label)| (id.as_str(), label.as_str())));
                }
                Msg::TagsList(tags) => {
                    self.all_tags = tags;
                }
                Msg::TagOp { id, result } => match result {
                    Ok(()) => {
                        self.load_tags_list();
                        if self.panel.as_ref().map(|p| p.id == id).unwrap_or(false) {
                            self.refresh_detail(&id);
                        }
                        self.start_load();
                    }
                    Err(e) => {
                        // Hiện NGUYÊN VĂN lỗi backend (kể cả CSRF) — không lách.
                        if let Some(p) = &mut self.panel {
                            if p.id == id {
                                p.tag_error = Some(e.clone());
                            }
                        }
                        self.error = Some(format!("Cập nhật tag thất bại: {e}"));
                    }
                },
                Msg::Export { format, result, .. } => {
                    self.exporting = false;
                    match result {
                        Ok(bytes) => self.save_export(&format, &bytes),
                        Err(e) => self.export_note = Some(format!("Xuất file thất bại: {e}")),
                    }
                }
                Msg::Sse(m) => self.handle_sse(m),
            }
            self.active = prev_active.min(self.tabs.len() - 1);
            self.handling_active_tab = true;
        }
        // throttle-a: còn hàng đợi/chỗ trống hoặc còn dấu cần tải tự động
        // thì cho cổng gộp chạy ngay trong frame này (tải bù sau khi xong,
        // poll bị cổng giữ lại, hoặc chỗ đồng thời vừa nhả).
        self.dispatch_queued_loads();
        self.try_auto_reloads(Instant::now());
        // Còn toast sống thì hẹn frame đều để toast tự hết hạn đúng
        // 10s kể cả khi cửa sổ chính đang rảnh (v0.1.13).
        if !self.toasts.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
        // Poll dự phòng (v0.1.2): SSE không Connected thì tự tải lại trang 1
        // mỗi 10s theo đúng luật làm mới LIVE — dữ liệu không bao giờ đứng
        // yên kể cả khi kênh SSE hỏng hẳn. SSE nối lại là poll tự tắt.
        {
            let gate = crate::sse::PollGate {
                live_on: self.live_on,
                paused: self.paused,
                connected: self.conn_state_display() == ConnState::Connected,
                page: self.page,
                panel_open: self.panel.is_some(),
                has_search: !self.q.trim().is_empty(),
                since_last_poll: self.last_poll_at.elapsed(),
            };
            if crate::sse::should_fallback_poll(&gate) {
                // throttle-a: poll 10 giây giữ nguyên nhịp nhưng đi qua cùng
                // cổng gộp tự động 2 giây — đang tải dở thì gộp thành tải bù
                // sau khi xong thay vì chồng thêm một tải.
                self.last_poll_at = Instant::now();
                self.request_auto_reload(Instant::now());
            }
        }
        {
            // throttle-a: hẹn repaint đúng mốc cổng tự động tới lượt (tối
            // đa còn lại trong khoảng giãn 2 giây) hoặc 100ms khi còn hàng
            // đợi chờ chỗ đồng thời; nhịp nền bên dưới giữ nguyên.
            let now = Instant::now();
            let mut delay: Option<Duration> = if self.loading {
                Some(Duration::from_millis(500))
            } else if self.live_on {
                // Nhịp chậm 5s CHỈ để: mốc "mất kết nối >15s" (§3.4) kịp lật trạng
                // thái và tray tooltip kịp tươi. Ngoài ra UI ngủ theo sự kiện.
                Some(Duration::from_secs(5))
            } else {
                None
            };
            if !self.queued_loads.is_empty() {
                delay = Some(delay.map_or(Duration::from_millis(100), |d| {
                    d.min(Duration::from_millis(100))
                }));
            }
            for t in &self.tabs {
                if let Some(d) = t.auto_retry_delay(now) {
                    delay = Some(delay.map_or(d, |cur| cur.min(d)));
                }
            }
            if let Some(d) = delay {
                ctx.request_repaint_after(d);
            }
        }

        // Esc và phím tắt không tác động tới tab/panel dưới Changelog.
        if self.changelog.is_none() || self.mini_mode {
            self.handle_keys(ctx);
        }
        self.render_toast_window(ctx);
        if self.mini_mode {
            // Chế độ thu nhỏ v2: ẨN HẾT — cửa sổ không trang trí, panel
            // không khung, bảng không header: chỉ còn đúng 3 hàng log
            // trên nền trong suốt 65%. Bung ra bằng double-click lên
            // dải, phím F9, hoặc menu tray. Kéo chuột trên dải để di
            // chuyển cửa sổ (không còn thanh tiêu đề để kéo).
            egui::CentralPanel::default()
                .frame(egui::Frame::none())
                .show(ctx, |ui| {
                    if self.loading && !self.loaded_once {
                        ui.label("Đang tải…");
                        return;
                    }
                    if let Some(err) = &self.error {
                        ui.colored_label(
                            Color32::from_rgb(0xDC, 0x26, 0x26),
                            format!("Lỗi: {err}"),
                        );
                    }
                    self.render_table(ui);
                });
            let (dbl, pressed) = ctx.input(|i| {
                (
                    i.pointer.button_double_clicked(egui::PointerButton::Primary),
                    i.pointer.button_pressed(egui::PointerButton::Primary),
                )
            });
            if dbl {
                self.set_mini(ctx, false);
            } else if pressed {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            self.update_tray_tooltip();
            return;
        }
        self.render_topbar(ctx);
        self.render_tabbar(ctx);
        self.render_filters(ctx);
        self.render_pagination(ctx);
        self.render_detail_panel(ctx);
        egui::CentralPanel::default().show(ctx, |ui| {
            if self.loading && !self.loaded_once {
                ui.label("Đang tải…");
                return;
            }
            if let Some(err) = &self.error {
                ui.colored_label(Color32::from_rgb(0xDC, 0x26, 0x26), format!("Lỗi: {err}"));
                if ui.button("Thử lại").clicked() {
                    self.error = None;
                    self.start_load();
                }
            }
            if let Some(note) = &self.export_note {
                ui.label(RichText::new(note.as_str()).size(11.0).color(ui.visuals().weak_text_color()));
            }
            match self.mode {
                ViewMode::Requests => {
                    if self.items.is_empty() && !self.loading {
                        ui.label("Chưa có request nào khớp bộ lọc");
                        if ui.button("Đặt lại bộ lọc").clicked() {
                            self.reset_filters();
                        }
                        return;
                    }
                    self.render_table(ui);
                }
                ViewMode::Turns => {
                    if self.turns.is_empty() && !self.loading {
                        ui.label("Chưa có lượt nào khớp bộ lọc");
                        if ui.button("Đặt lại bộ lọc").clicked() {
                            self.reset_filters();
                        }
                        return;
                    }
                    self.render_turns(ui);
                }
            }
        });
        self.render_settings(ctx);
        // Khi bung từ mini/tray, đợi viewport thực sự lớn lên rồi mới cuộn.
        if !self.offscreen_start && ctx.screen_rect().height() > 80.0 {
            if let Some(changelog) = &mut self.changelog {
                if !changelog.show(ctx) {
                    self.changelog = None;
                    self.cfg.changelog_seen_version = crate::changelog::VERSION.to_owned();
                    if let Err(e) = crate::config::save(&self.cfg) {
                        self.state_dirty = true;
                        crate::log::line(&format!("Không lưu được phiên bản Changelog: {e}"));
                    }
                }
            }
        }
        self.update_tray_tooltip();
    }
}

impl NhLogsApp {
    /// Đưa cửa sổ về hình học đã nhớ (hoặc mặc định 1440×860) — dùng
    /// khi cửa sổ sinh ngoài màn hình (offscreen_start) được mở lần đầu,
    /// hoặc khi start_in_tray mà tray hỏng nên phải tự hiện ở frame đầu.
    fn restore_geometry_cmds(&self, ctx: &egui::Context) {
        let (w, h) = match (self.cfg.win_w, self.cfg.win_h) {
            (Some(w), Some(h)) if w >= 800.0 && h >= 500.0 => (w, h),
            _ => (1440.0, 860.0),
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(w, h)));
        if let (Some(x), Some(y)) = (self.cfg.win_x, self.cfg.win_y) {
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(x, y)));
        }
    }

    /// Thu cửa sổ về cỡ dải thu nhỏ: giữ nguyên bề rộng hiện tại, cao
    /// vừa đúng 3 hàng (3×26 = 78) — và TẮT trang trí cửa sổ (thanh
    /// tiêu đề/nút) để chỉ còn đúng 3 hàng log (mini v2).
    fn apply_mini_size(&self, ctx: &egui::Context) {
        let w = ctx
            .input(|i| i.viewport().inner_rect.map(|r| r.width()))
            .filter(|w| *w >= 500.0)
            .or(self.cfg.win_w)
            .unwrap_or(1440.0);
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(w, 80.0)));
        ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(false));
    }

    /// Bật/tắt chế độ thu nhỏ (v0.1.13 — lệnh của chủ 2026-12-09 22:26):
    /// cửa sổ chỉ còn 3 dòng log đầu tiên + nền trong suốt 65%. Thoát
    /// thu nhỏ = về hình học đã nhớ + opacity 1.0.
    fn set_mini(&mut self, ctx: &egui::Context, on: bool) {
        if self.mini_mode == on {
            return;
        }
        self.mini_mode = on;
        self.mini_applied = true;
        if on {
            self.apply_mini_size(ctx);
            crate::tray::set_window_opacity(0.65);
            crate::log::line("mini mode ON");
        } else {
            ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(true));
            self.restore_geometry_cmds(ctx);
            crate::tray::set_window_opacity(1.0);
            crate::log::line("mini mode OFF");
        }
    }

    /// Xử lý 1 action từ tray (đi qua pump thread + mpsc, xem tray.rs).
    fn handle_tray_action(&mut self, ctx: &egui::Context, action: TrayAction) {
        match action {
            TrayAction::Show => {
                if self.offscreen_start {
                    self.offscreen_start = false;
                    if !self.mini_mode {
                        self.restore_geometry_cmds(ctx);
                    }
                    crate::log::line("window restored from off-screen start");
                }
                self.window_hidden = false;
                // v0.1.15: gửi Visible(true) để đồng bộ lại cache cờ
                // VISIBLE của winit với thực tế (cửa sổ vừa được hiện
                // bằng ShowWindow thô ở pump). Giả định cũ v0.1.7
                // "egui tự đồng bộ trạng thái hiển thị từ winit mỗi
                // frame" là SAI — winit không đọc lại thực tế, cache
                // lệch khiến lệnh ẩn sau đó thành no-op (gốc rễ lỗi
                // bấm X không ẩn). Visible(true) trên cửa sổ đang
                // hiện là ShowWindow(SW_SHOW) thừa, không chớp.
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                crate::log::line("window shown (tray Show)");
            }
            TrayAction::OnlyErrors => {
                if self.offscreen_start {
                    self.offscreen_start = false;
                    if !self.mini_mode {
                        self.restore_geometry_cmds(ctx);
                    }
                    crate::log::line("window restored from off-screen start");
                }
                self.window_hidden = false;
                // Đồng bộ cache VISIBLE của winit (xem TrayAction::Show).
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                crate::log::line("window shown (tray OnlyErrors)");
                if self.outcome != "final_error" {
                    self.outcome = "final_error".to_string();
                    self.apply_filter_change();
                }
            }
            TrayAction::TogglePause => {
                self.toggle_pause();
            }
            TrayAction::OpenWebUi => self.open_web_ui(),
            TrayAction::Quit => self.quit_app(ctx),
            TrayAction::ToggleMini => {
                let on = !self.mini_mode;
                self.set_mini(ctx, on);
            }
            TrayAction::HideToTray => {
                // Cửa sổ đã bị ẩn ở mức Win32 bởi subclass proc (tray.rs)
                // ngay khi người dùng bấm X — ở đây chỉ đồng bộ trạng
                // thái để vòng lặp khi ẩn (repaint 400ms + tray) chạy đúng.
                self.window_hidden = true;
                crate::log::line("window hidden (close -> tray, win32)");
            }
        }
    }

    /// Thoát THẬT — dùng chung cho menu tray và nút "Thoát" trong Cấu
    /// hình: đánh dấu quitting (để close_requested không bị chặn xuống
    /// tray), dừng SSE, đóng viewport, và process::exit(0) là đường ra
    /// bảo đảm cuối cùng kể cả khi vòng lặp eframe đã ngủ.
    fn quit_app(&mut self, ctx: &egui::Context) {
        crate::log::line("quit_app");
        self.quitting = true;
        self.stop_sse();
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        std::process::exit(0);
    }

    /// Mở Web UI (base_url) bằng trình duyệt mặc định — dùng chung cho nút
    /// topbar và menu tray. Lỗi được hiện ở topbar (browser_note), không
    /// nuốt im lặng như bản cũ.
    fn open_web_ui(&mut self) {
        match open_browser(&self.cfg.base_url.clone()) {
            Ok(()) => self.browser_note = None,
            Err(e) => self.browser_note = Some(e),
        }
    }

    fn reset_filters(&mut self) {
        self.q.clear();
        self.outcome.clear();
        self.leg_id.clear();
        self.cache_status.clear();
        self.request_type.clear();
        self.client_ids.clear();
        self.client_search.clear();
        self.error_class.clear();
        self.tag_filter.clear();
        self.triage = [false; 7];
        // Đặt lại về mặc định Web UI: khoảng 1h (DEFAULT_LOGS_FILTER)
        self.since_preset = "1h".to_string();
        self.state_dirty = true;
        self.apply_filter_change();
    }

    /// Phím tắt (SPEC §9.4): Ctrl+F tìm · F5/Ctrl+R tải lại · Space tạm dừng
    /// LIVE · 1/2 đổi chế độ · Esc đóng panel · Ctrl+E xuất CSV · Enter mở
    /// chi tiết · ↑/↓ di chuyển chọn. Bỏ qua khi đang gõ trong ô nhập.
    fn handle_keys(&mut self, ctx: &egui::Context) {
        let editing = ctx.memory(|m| m.focused().is_some());
        let (ctrl_t, ctrl_w, ctrl_tab) = ctx.input(|i| {
            (
                i.modifiers.ctrl && i.key_pressed(egui::Key::T),
                i.modifiers.ctrl && i.key_pressed(egui::Key::W),
                i.modifiers.ctrl && i.key_pressed(egui::Key::Tab),
            )
        });
        if ctrl_t && !editing {
            self.new_tab();
            return;
        }
        if ctrl_w && !editing {
            let idx = self.active;
            self.close_tab(idx);
            return;
        }
        if ctrl_tab && !editing && self.tabs.len() > 1 {
            let next = (self.active + 1) % self.tabs.len();
            self.switch_tab(next);
            return;
        }
        let (esc, enter, up, down, f5, ctrl_r, ctrl_f, ctrl_e, space, one, two, f9) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::Escape),
                i.key_pressed(egui::Key::Enter),
                i.key_pressed(egui::Key::ArrowUp),
                i.key_pressed(egui::Key::ArrowDown),
                i.key_pressed(egui::Key::F5),
                i.key_pressed(egui::Key::F9),
                i.modifiers.ctrl && i.key_pressed(egui::Key::R),
                i.modifiers.ctrl && i.key_pressed(egui::Key::F),
                i.modifiers.ctrl && i.key_pressed(egui::Key::E),
                i.key_pressed(egui::Key::Space),
                i.key_pressed(egui::Key::Num1),
                i.key_pressed(egui::Key::Num2),
            )
        });
        if esc && self.panel.is_some() && !editing {
            self.panel = None;
            self.restore_panel_id = String::new();
            return;
        }
        if editing {
            return;
        }
        if ctrl_f {
            ctx.memory_mut(|m| m.request_focus(egui::Id::new("search_box")));
        }
        if f5 || ctrl_r {
            self.start_load();
        }
        if ctrl_e {
            self.start_export("csv");
        }
        if f9 {
            let on = !self.mini_mode;
            self.set_mini(ctx, on);
        }
        if space {
            self.toggle_pause();
        }
        if one {
            self.set_mode(ViewMode::Requests);
        }
        if two {
            self.set_mode(ViewMode::Turns);
        }
        if self.mode == ViewMode::Requests && !self.items.is_empty() {
            let last = self.items.len() - 1;
            let current = self.selected.filter(|&i| i <= last);
            if down || up {
                let next = match current {
                    Some(i) if up => i.saturating_sub(1),
                    Some(i) => (i + 1).min(last),
                    None => 0,
                };
                self.select_request(next, enter);
                self.reveal_selected = true;
            } else if enter {
                self.select_request(current.unwrap_or(0), true);
            }
        }
    }

    fn render_topbar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("topbar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.heading("NH Logs");
                ui.separator();
                match (&self.health, &self.health_error) {
                    (Some(h), _) => {
                        let rv = self
                            .sse_routing_version
                            .clone()
                            .unwrap_or_else(|| h.routing_version.clone());
                        let rv_txt = match &rv {
                            serde_json::Value::Number(n) => n.to_string(),
                            serde_json::Value::String(s) => s.clone(),
                            _ => "—".to_string(),
                        };
                        ui.label(RichText::new(format!("● Daemon v{} · routing v{}", h.version, rv_txt)).color(Color32::from_rgb(0x04, 0x78, 0x57)));
                        ui.label(format!("streams: {}", h.active_streams));
                    }
                    (None, Some(e)) => {
                        ui.label(RichText::new("● Daemon mất kết nối").color(Color32::from_rgb(0xDC, 0x26, 0x26)))
                            .on_hover_text(e.as_str());
                    }
                    _ => {
                        ui.label("● Đang kết nối daemon…");
                    }
                }
                ui.separator();
                // Chấm LIVE + trạng thái SSE (§3.4)
                let state = self.conn_state_display();
                let (dot, dot_color, state_txt) = if !self.live_on {
                    ("○", Color32::GRAY, "LIVE tắt")
                } else if self.paused {
                    ("●", Color32::GRAY, "Tạm dừng")
                } else {
                    match state {
                        ConnState::Connected => ("●", Color32::from_rgb(0x04, 0x78, 0x57), "LIVE"),
                        ConnState::Reconnecting => ("●", Color32::from_rgb(0xB4, 0x53, 0x09), "Đang nối lại…"),
                        ConnState::Lost => ("●", Color32::from_rgb(0xDC, 0x26, 0x26), "Mất kết nối"),
                    }
                };
                ui.label(RichText::new(format!("{dot} {state_txt}")).color(dot_color));
                if self.live_on {
                    if ui.button(if self.paused { "Tiếp tục" } else { "Tạm dừng" }).clicked() {
                        self.toggle_pause();
                    }
                }
                if ui.checkbox(&mut self.live_on, "LIVE").on_hover_text("Bật/tắt kênh SSE").changed() {
                    self.resume_live(false);
                }
                // "Chỉ lỗi" là nút BẬT/TẮT (v0.1.7 — bản cũ một chiều: bật
                // xong bấm nữa không tắt được, chủ phàn nàn 2026-12-09).
                // selectable_label cho thấy trạng thái đang bật.
                let only_errors = self.outcome == "final_error";
                if pill(ui, "Chỉ lỗi", only_errors, palette::DANGER).clicked() {
                    self.outcome = if only_errors {
                        String::new()
                    } else {
                        "final_error".to_string()
                    };
                    self.apply_filter_change();
                }
                ui.separator();
                if ui.button("Mở Web UI").clicked() {
                    self.open_web_ui();
                }
                if let Some(note) = &self.browser_note {
                    ui.colored_label(Color32::from_rgb(0xDC, 0x26, 0x26), note.as_str());
                }
                if ui.button("Tải lại").clicked() {
                    self.start_load();
                }
                if ui.button("Cấu hình").clicked() {
                    self.show_settings = !self.show_settings;
                }
                if ui.button("Changelog").clicked() {
                    self.changelog = Some(crate::changelog::Changelog::new());
                }
                if ui
                    .button("Thu nhỏ")
                    .on_hover_text("Thu cửa sổ còn 3 dòng log + nền trong suốt 65% (F9)")
                    .clicked()
                {
                    self.set_mini(ctx, true);
                }
                // v0.1.16: nút Cập nhật — kiểm tra/tải/thay exe/khởi
                // động lại, chủ không phải tải tay từ GitHub nữa.
                match &self.update_state {
                    UpdateState::Idle => {
                        if ui
                            .button("Cập nhật")
                            .on_hover_text("Kiểm tra bản mới trên GitHub")
                            .clicked()
                        {
                            self.start_update_check(false);
                        }
                    }
                    UpdateState::Checking => {
                        ui.add_enabled(false, egui::Button::new("Đang kiểm tra…"));
                    }
                    UpdateState::UpToDate => {
                        if ui
                            .button("Đã mới nhất ✓")
                            .on_hover_text("Bấm để kiểm tra lại")
                            .clicked()
                        {
                            self.start_update_check(false);
                        }
                    }
                    UpdateState::Available(info) => {
                        let info = info.clone();
                        let label = format!("⬆ Có bản {} — cập nhật", info.tag);
                        if ui
                            .button(RichText::new(label).strong())
                            .on_hover_text("Tải về, tự thay bản cũ và khởi động lại")
                            .clicked()
                        {
                            self.start_update_download(info);
                        }
                    }
                    UpdateState::Downloading(pct) => {
                        ui.add_enabled(false, egui::Button::new(format!("Đang tải… {pct}%")));
                    }
                    UpdateState::Failed(e) => {
                        let e = e.clone();
                        if ui
                            .button(RichText::new("Cập nhật lỗi").color(Color32::from_rgb(0xDC, 0x26, 0x26)))
                            .on_hover_text(format!("{e}\nBấm để thử lại"))
                            .clicked()
                        {
                            self.start_update_check(false);
                        }
                    }
                }
            });
        });
        // LIVE tắt/bật có hiệu lực ngay
        if self.live_on && self.sse_stop.load(Ordering::Relaxed) {
            self.start_sse();
        }
        if !self.live_on && !self.sse_stop.load(Ordering::Relaxed) {
            self.stop_sse();
        }
    }

    /// Thanh tab (v0.1.22): mỗi tab bộ lọc riêng, tên tự sinh từ bộ
    /// lọc, bấm đúp đổi tên, × đóng, + sao chép bộ lọc tab hiện tại.
    fn render_tabbar(&mut self, ctx: &egui::Context) {
        enum Act {
            Switch(usize),
            Close(usize),
            New,
            Rename(usize),
        }
        let mut act: Option<Act> = None;
        let known = self.cfg.known_clients.clone();
        let frame = egui::Frame::none()
            .fill(if ctx.style().visuals.dark_mode {
                palette::BG
            } else {
                Color32::from_rgb(0xF1, 0xF5, 0xF9)
            })
            .inner_margin(egui::Margin { left: 8.0, right: 8.0, top: 6.0, bottom: 0.0 });
        egui::TopBottomPanel::top("tabbar").frame(frame).show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for idx in 0..self.tabs.len() {
                    let is_active = idx == self.active;
                    if self.renaming == Some(idx) {
                        let edit = ui.add(
                            egui::TextEdit::singleline(&mut self.rename_buf)
                                .desired_width(190.0)
                                .hint_text("Tên tab (trống = tự sinh)"),
                        );
                        edit.request_focus();
                        if edit.lost_focus()
                            || ui.input(|i| i.key_pressed(egui::Key::Enter))
                        {
                            self.tabs[idx].custom_name = self.rename_buf.trim().to_string();
                            self.renaming = None;
                            self.state_dirty = true;
                        }
                        continue;
                    }
                    let name = self.tabs[idx].display_name(&known);
                    let badge = self.tabs[idx].unseen_errors;
                    let dark = ui.visuals().dark_mode;
                    let font = egui::FontId::proportional(12.5);
                    let name_w = ui
                        .painter()
                        .layout_no_wrap(name.clone(), font.clone(), Color32::WHITE)
                        .size()
                        .x;
                    let badge_w = if badge > 0 && !is_active {
                        14.0 + badge.to_string().len() as f32 * 7.0
                    } else {
                        0.0
                    };
                    let tab_w = name_w + badge_w + 44.0;
                    let (rect, resp) =
                        ui.allocate_exact_size(egui::vec2(tab_w, 30.0), egui::Sense::click());
                    let painter = ui.painter_at(rect);
                    let (fill, fg) = if is_active {
                        (
                            if dark { Color32::from_rgb(0x1B, 0x2A, 0x47) } else { Color32::WHITE },
                            if dark { palette::TEXT } else { Color32::from_rgb(0x0F, 0x17, 0x2A) },
                        )
                    } else if resp.hovered() {
                        (
                            if dark { palette::SURFACE } else { Color32::from_rgb(0xE2, 0xE8, 0xF0) },
                            if dark { palette::TEXT } else { Color32::from_rgb(0x33, 0x41, 0x55) },
                        )
                    } else {
                        (
                            if dark { palette::SURFACE } else { Color32::from_rgb(0xF1, 0xF5, 0xF9) },
                            palette::MUTED,
                        )
                    };
                    let rounding = egui::Rounding { nw: 8.0, ne: 8.0, sw: 0.0, se: 0.0 };
                    painter.rect(
                        rect,
                        rounding,
                        fill,
                        egui::Stroke::new(1.0, if dark { palette::BORDER } else { Color32::from_rgb(0xCB, 0xD5, 0xE1) }),
                    );
                    if is_active {
                        painter.line_segment(
                            [
                                egui::pos2(rect.min.x + 8.0, rect.min.y + 1.0),
                                egui::pos2(rect.max.x - 8.0, rect.min.y + 1.0),
                            ],
                            egui::Stroke::new(2.0, palette::ACCENT),
                        );
                    }
                    painter.text(
                        egui::pos2(rect.min.x + 12.0, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        &name,
                        font.clone(),
                        fg,
                    );
                    if badge > 0 && !is_active {
                        let pill_rect = egui::Rect::from_center_size(
                            egui::pos2(rect.min.x + 16.0 + name_w + badge_w / 2.0, rect.center().y),
                            egui::vec2(badge_w - 4.0, 16.0),
                        );
                        painter.rect_filled(pill_rect, egui::Rounding::same(8.0), palette::DANGER);
                        painter.text(
                            pill_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            badge.to_string(),
                            egui::FontId::proportional(11.0),
                            Color32::WHITE,
                        );
                    }
                    // Nút × trong tab
                    let close_rect = egui::Rect::from_center_size(
                        egui::pos2(rect.max.x - 13.0, rect.center().y),
                        egui::vec2(16.0, 16.0),
                    );
                    let close_resp = ui.interact(
                        close_rect,
                        egui::Id::new(("tab-close", idx)),
                        egui::Sense::click(),
                    );
                    if close_resp.hovered() {
                        painter.rect_filled(
                            close_rect,
                            egui::Rounding::same(4.0),
                            if dark { palette::SURFACE_2 } else { Color32::from_rgb(0xE2, 0xE8, 0xF0) },
                        );
                    }
                    painter.text(
                        close_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "×",
                        egui::FontId::proportional(13.0),
                        if close_resp.hovered() { fg } else { palette::MUTED },
                    );
                    if close_resp.clicked() {
                        act = Some(Act::Close(idx));
                    } else if resp.double_clicked() {
                        act = Some(Act::Rename(idx));
                    } else if resp.clicked() && !is_active {
                        act = Some(Act::Switch(idx));
                    }
                }
                // Nút + viền đứt như mockup
                let (rect, resp) =
                    ui.allocate_exact_size(egui::vec2(30.0, 30.0), egui::Sense::click());
                let painter = ui.painter_at(rect);
                let dark = ui.visuals().dark_mode;
                if resp.hovered() {
                    painter.rect_filled(
                        rect,
                        egui::Rounding::same(8.0),
                        if dark { palette::SURFACE } else { Color32::from_rgb(0xE2, 0xE8, 0xF0) },
                    );
                }
                let border = if dark { palette::BORDER } else { Color32::from_rgb(0xCB, 0xD5, 0xE1) };
                let dash = egui::Stroke::new(1.0, border);
                for (a, b) in [
                    (rect.left_top(), rect.right_top()),
                    (rect.right_top(), rect.right_bottom()),
                    (rect.right_bottom(), rect.left_bottom()),
                    (rect.left_bottom(), rect.left_top()),
                ] {
                    painter.add(egui::Shape::dashed_line(&[a, b], dash, 4.0, 3.0));
                }
                painter.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "+",
                    egui::FontId::proportional(15.0),
                    palette::MUTED,
                );
                if resp.clicked() {
                    act = Some(Act::New);
                }
                resp.on_hover_text("Tab mới, sao chép bộ lọc tab hiện tại (Ctrl+T)");
            });
        });
        match act {
            Some(Act::Switch(idx)) => self.switch_tab(idx),
            Some(Act::Close(idx)) => self.close_tab(idx),
            Some(Act::New) => self.new_tab(),
            Some(Act::Rename(idx)) => {
                self.rename_buf = self.tabs[idx].display_name(&known);
                self.renaming = Some(idx);
            }
            None => {}
        }
    }

    fn render_client_filter(&mut self, ui: &mut egui::Ui) {
        let popup = ui.make_persistent_id(("client_filter", self.uid));
        let title = format!("Client: {}", self.client_summary(&self.cfg.known_clients, false));
        let font = egui::TextStyle::Button.resolve(ui.style());
        let label = elide_to_width(ui, &title, font.clone(), 222.0);
        let button = ui.add_sized([252.0, 24.0], egui::Button::new(format!("{label}  ▾")))
            .on_hover_text(title);
        if button.clicked() {
            self.client_search.clear();
            ui.memory_mut(|m| m.toggle_popup(popup));
        }
        egui::popup::popup_below_widget(ui, popup, &button,
            egui::popup::PopupCloseBehavior::CloseOnClickOutside, |ui| {
                ui.set_width(364.0);
                let search = ui.add(egui::TextEdit::singleline(&mut self.client_search)
                    .hint_text("Tìm client theo tên…"));
                if button.clicked() { search.request_focus(); }
                let needle = self.client_search.trim().to_lowercase();
                let mut choices = self.cfg.known_clients.clone();
                // ID khôi phục từ config có thể chưa nằm trong trang mới nhất.
                for id in &self.client_ids {
                    if !choices.iter().any(|(k, _)| k == id) {
                        choices.push((id.clone(), id.clone()));
                    }
                }
                choices.retain(|(_, label)| label.to_lowercase().contains(&needle));
                choices.sort_by_cached_key(|(_, label)| label.to_lowercase());
                let before = self.client_ids.clone();
                ui.horizontal(|ui| {
                    if ui.button("Chọn tất cả").clicked() {
                        for (id, _) in &choices {
                            if !self.client_ids.contains(id) { self.client_ids.push(id.clone()); }
                        }
                    }
                    if ui.button("Bỏ chọn tất cả").clicked() {
                        self.client_ids.retain(|id| !choices.iter().any(|(k, _)| k == id));
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical().max_height(290.0).show(ui, |ui| {
                    if choices.is_empty() { ui.label("Không có client phù hợp"); }
                    for (id, name) in choices {
                        let mut checked = self.client_ids.contains(&id);
                        let short = elide_to_width(ui, &name, font.clone(), ui.available_width() - 44.0);
                        let row = ui.add_sized([ui.available_width(), 28.0],
                            egui::Checkbox::new(&mut checked, short)).on_hover_text(name);
                        if row.changed() {
                            if checked { self.client_ids.push(id); }
                            else { self.client_ids.retain(|k| k != &id); }
                        }
                    }
                });
                if before != self.client_ids {
                    self.state_dirty = true;
                    self.apply_filter_change();
                }
            });
    }

    fn render_filters(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("filters").show(ctx, |ui| {
            ui.horizontal(|ui| {
                // chuyển chế độ (SPEC §5): [Theo Request | Theo Lượt]
                if pill(ui, "Theo Request", self.mode == ViewMode::Requests, palette::ACCENT).clicked()
                    && self.mode != ViewMode::Requests
                {
                    self.set_mode(ViewMode::Requests);
                }
                if pill(ui, "Theo Lượt", self.mode == ViewMode::Turns, palette::ACCENT).clicked()
                    && self.mode != ViewMode::Turns
                {
                    self.set_mode(ViewMode::Turns);
                }
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut self.q)
                        .id(egui::Id::new("search_box"))
                        .desired_width(280.0)
                        .hint_text("request_id, session, prompt hoặc leg…"),
                );
                if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    self.apply_filter_change();
                }
                if ui.button("Lọc").clicked() {
                    self.apply_filter_change();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.render_col_menu(ui);
                });
            });
            // Hàng preset khoảng + kết quả gộp một hàng như mockup;
            // chip Lỗi cuối chọn = đỏ, còn lại xanh.
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Khoảng:").color(ui.visuals().weak_text_color()));
                for (label, value, _) in SINCE_PRESETS {
                    let selected = self.since_preset == value;
                    if pill(ui, label, selected, palette::ACCENT).clicked() && !selected {
                        self.since_preset = value.to_string();
                        self.state_dirty = true;
                        self.apply_filter_change();
                    }
                }
                ui.separator();
                for (label, value) in OUTCOMES {
                    let selected = self.outcome == value;
                    let text = self.outcome_chip_label(label, value);
                    let accent = if value == "final_error" {
                        palette::DANGER
                    } else {
                        palette::ACCENT
                    };
                    if pill(ui, &text, selected, accent).clicked() && !selected {
                        self.outcome = value.to_string();
                        self.apply_filter_change();
                    }
                }
            });
            // Hàng cờ triage (chỉ chế độ Requests — như Web UI)
            if self.mode == ViewMode::Requests {
                ui.horizontal_wrapped(|ui| {
                    let mut toggled: Option<usize> = None;
                    for idx in 0..TRIAGE_CHIPS.len() {
                        let text = self.triage_chip_label(idx);
                        if pill(ui, &text, self.triage[idx], palette::ACCENT).clicked() {
                            toggled = Some(idx);
                        }
                    }
                    if let Some(idx) = toggled {
                        self.triage[idx] = !self.triage[idx];
                        self.apply_filter_change();
                    }
                });
            }
            ui.collapsing("Bộ lọc nâng cao", |ui| {
                ui.horizontal(|ui| {
                    ui.label("Leg ID:");
                    ui.add(egui::TextEdit::singleline(&mut self.leg_id).desired_width(90.0).hint_text("vd: A-1"));
                    ui.label("Cache:");
                    egui::ComboBox::from_id_salt("cache_status")
                        .selected_text(match self.cache_status.as_str() {
                            "hit" => "Cache Hit (>0)",
                            "miss" => "Cache Miss (=0)",
                            _ => "— Tất cả —",
                        })
                        .show_ui(ui, |ui| {
                            for (v, l) in [("", "— Tất cả —"), ("hit", "Cache Hit (>0)"), ("miss", "Cache Miss (=0)")] {
                                if ui.selectable_value(&mut self.cache_status, v.to_string(), l).changed() {
                                    self.apply_filter_change();
                                }
                            }
                        });
                    ui.label("Loại:");
                    egui::ComboBox::from_id_salt("request_type")
                        .selected_text(if self.request_type.is_empty() { "— Tất cả —".to_string() } else { self.request_type.clone() })
                        .show_ui(ui, |ui| {
                            for v in ["", "TEXT_TOOL", "VISION", "IMAGE", "VIDEO"] {
                                let l = if v.is_empty() { "— Tất cả —" } else { v };
                                if ui.selectable_value(&mut self.request_type, v.to_string(), l).changed() {
                                    self.apply_filter_change();
                                }
                            }
                        });
                });
                ui.horizontal(|ui| {
                    self.render_client_filter(ui);
                    ui.label("Lớp lỗi:");
                    egui::ComboBox::from_id_salt("error_class")
                        .selected_text(if self.error_class.is_empty() { "— Tất cả —".to_string() } else { self.error_class.clone() })
                        .show_ui(ui, |ui| {
                            for v in ERROR_CLASSES {
                                let l = if v.is_empty() { "— Tất cả —" } else { v };
                                if ui.selectable_value(&mut self.error_class, v.to_string(), l).changed() {
                                    self.apply_filter_change();
                                }
                            }
                        });
                    ui.label("Tag:");
                    let tags_snapshot = self.all_tags.clone();
                    egui::ComboBox::from_id_salt("tag_filter")
                        .selected_text(if self.tag_filter.is_empty() { "— Tất cả —".to_string() } else { self.tag_filter.clone() })
                        .show_ui(ui, |ui| {
                            if ui.selectable_value(&mut self.tag_filter, String::new(), "— Tất cả —").changed() {
                                self.apply_filter_change();
                            }
                            for t in &tags_snapshot {
                                if ui.selectable_value(&mut self.tag_filter, t.clone(), t.as_str()).changed() {
                                    self.apply_filter_change();
                                }
                            }
                        });
                    if ui.button("Áp dụng").clicked() {
                        self.apply_filter_change();
                    }
                    if ui.button("Đặt lại bộ lọc").clicked() {
                        self.reset_filters();
                    }
                    ui.separator();
                    ui.menu_button("Xuất file ▾", |ui| {
                        if ui.button("CSV").clicked() {
                            self.start_export("csv");
                            ui.close_menu();
                        }
                        if ui.button("JSONL").clicked() {
                            self.start_export("jsonl");
                            ui.close_menu();
                        }
                        if ui.button("JSON").clicked() {
                            self.start_export("json");
                            ui.close_menu();
                        }
                    });
                });
            });
            // dòng tóm tắt (§5)
            match self.mode {
                ViewMode::Requests => {
                    // Web UI: formatPct mặc định 1 chữ số thập phân ("33,0%")
                    let cache_txt = format::format_pct(self.summary.get("cache_hit_pct").copied(), 1);
                    let cost_txt = self
                        .summary
                        .get("total_cost_vnd")
                        .map(|v| format::format_vnd(*v))
                        .unwrap_or_else(|| "—".to_string());
                    ui.label(format!(
                        "Tổng {} dòng · Cache {} · Chi phí {}",
                        format::format_number(self.total),
                        cache_txt,
                        cost_txt
                    ));
                }
                ViewMode::Turns => {
                    let cache_txt = format::format_pct(self.turns_summary.get("avg_cache_pct").copied(), 1);
                    let cost_txt = self
                        .turns_summary
                        .get("avg_cost_per_turn_vnd")
                        .map(|v| format::format_vnd(*v))
                        .unwrap_or_else(|| "—".to_string());
                    ui.label(format!(
                        "Tổng {} lượt · Cache TB {} · TB {}/lượt",
                        format::format_number(self.turns_total),
                        cache_txt,
                        cost_txt
                    ));
                }
            }
        });
    }

    fn render_pagination(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("pagination").show(ctx, |ui| {
            ui.horizontal(|ui| {
                let total = match self.mode {
                    ViewMode::Requests => self.total,
                    ViewMode::Turns => self.turns_total,
                };
                ui.label(format!("Tổng {} dòng", format::format_number(total)));
                ui.separator();
                egui::ComboBox::from_id_salt("page_size")
                    .selected_text(format!("{} dòng/trang", self.page_size))
                    .show_ui(ui, |ui| {
                        for ps in [25i64, 50, 100] {
                            if ui.selectable_value(&mut self.page_size, ps, ps.to_string()).changed() {
                                self.cfg.page_size = self.page_size;
                                let _ = crate::config::save(&self.cfg);
                                self.apply_filter_change();
                            }
                        }
                    });
                if ui.add_enabled(self.page > 1, egui::Button::new("‹ Trang trước")).clicked() {
                    self.page -= 1;
                    self.start_load();
                }
                ui.label(format!("Trang {} / {}", self.page, self.total_pages()));
                if ui.add_enabled(self.page < self.total_pages(), egui::Button::new("Trang sau ›")).clicked() {
                    self.page += 1;
                    self.start_load();
                }
                if self.mode == ViewMode::Requests {
                    ui.separator();
                    for (mode, label) in [
                        (SelectionMode::StickyRow, "Dính hàng"),
                        (SelectionMode::FixedPos, "Cố định vị trí"),
                    ] {
                        let active = self.cfg.selection_mode == mode;
                        if pill(ui, label, active, palette::ACCENT).clicked() && !active {
                            self.cfg.selection_mode = mode;
                            self.state_dirty = true;
                            self.reconcile_selection();
                        }
                    }
                }
                if self.new_rows > 0 {
                    ui.separator();
                    if ui
                        .button(format!("Có {} dòng mới — về trang 1 ↑", self.new_rows))
                        .clicked()
                    {
                        self.new_rows = 0;
                        self.page = 1;
                        self.start_load();
                    }
                }
                // v0.1.12: chỉ báo tải lại nằm Ở ĐÂY — thanh dưới cùng là
                // một hàng ngang cố định, thêm chữ vào cuối hàng không
                // làm đổi chiều cao thanh nên bảng phía trên đứng yên
                // tuyệt đối. Trước đây nhãn "Đang tải lại…" nằm trong
                // luồng phía trên bảng: mỗi record mới qua SSE là bảng
                // bị đẩy xuống một dòng rồi bật lại — chớp liên tục
                // (chủ phàn nàn 2026-12-09 22:05).
                if self.loading {
                    ui.separator();
                    ui.label("Đang tải lại…");
                } else if self.exporting {
                    ui.separator();
                    ui.label("Đang xuất file…");
                }
            });
        });
    }

    fn update_tray_tooltip(&mut self) {
        if self.tray.is_none() {
            return;
        }
        let state = self.conn_state_display();
        let live_txt = if !self.live_on {
            "LIVE tắt"
        } else {
            match state {
                ConnState::Connected => "● LIVE",
                ConnState::Reconnecting => "Đang nối lại",
                ConnState::Lost => "Mất kết nối",
            }
        };
        let unseen: i64 = self.tabs.iter().map(|t| t.unseen_errors).sum();
        let text = format!("NH Logs — {} · {} lỗi chưa xem", live_txt, unseen);
        if text != self.tray_tooltip_cache {
            if let Some(tray) = &mut self.tray {
                tray.set_tooltip(&text);
            }
            self.tray_tooltip_cache = text;
        }
    }
}

/// Định nghĩa một cột bảng (v0.1.22): hiện/ẩn qua menu ☰ Cột, kéo
/// mép tiêu đề để chỉnh độ rộng; cột flex hấp thụ phần thừa trừ khi
/// chủ đã kéo nó thành độ rộng cố định.
struct ColDef {
    id: &'static str,
    label: &'static str,
    default_w: f32,
    flex: bool,
    right: bool,
    default_visible: bool,
}

const fn col(id: &'static str, label: &'static str, w: f32) -> ColDef {
    ColDef { id, label, default_w: w, flex: false, right: false, default_visible: true }
}
const fn col_r(id: &'static str, label: &'static str, w: f32) -> ColDef {
    ColDef { id, label, default_w: w, flex: false, right: true, default_visible: true }
}
const fn col_flex(id: &'static str, label: &'static str, w: f32) -> ColDef {
    ColDef { id, label, default_w: w, flex: true, right: false, default_visible: true }
}
const fn col_hidden(id: &'static str, label: &'static str, w: f32) -> ColDef {
    ColDef { id, label, default_w: w, flex: false, right: false, default_visible: false }
}

const REQ_COLS: &[ColDef] = &[
    col("time", "Thời gian", 130.0),
    col("kind", "Loại", 104.0),
    col("client", "Client", 118.0),
    col("session", "Session", 130.0),
    col("model", "Model", 150.0),
    col("proto", "Giao thức", 86.0),
    col_flex("path", "Đường đi / Nguồn lỗi", 150.0),
    col_hidden("turn", "Turn", 150.0),
    col_r("tokens", "Tokens / Cache", 260.0),
    col_r("latency", "Độ trễ", 66.0),
    col_r("cost", "Chi phí", 66.0),
    col("tags", "Tags", 84.0),
];

const TURN_COLS: &[ColDef] = &[
    col("toggle", "", 64.0),
    col("time", "Thời gian", 118.0),
    col("client", "Client", 118.0),
    col_flex("turn_session", "Turn / Session", 200.0),
    col_hidden("session", "Session", 150.0),
    col_hidden("turn", "Turn", 150.0),
    col("requests", "Request", 76.0),
    col("kind", "Loại", 104.0),
    col("proto", "Giao thức", 86.0),
    col_r("tokens", "Tokens / Cache", 260.0),
    col_r("cost", "Chi phí", 66.0),
    col_r("latency", "Độ trễ", 66.0),
    col("error", "Nguồn lỗi", 210.0),
    col("tags", "Tags", 84.0),
];

/// Gộp trạng thái cột đã nhớ với định nghĩa: cột mới xuất hiện theo
/// mặc định, cột lạ trong config bị bỏ.
fn merged_col_cfg(
    defs: &[ColDef],
    saved: &[crate::config::ColCfg],
) -> Vec<crate::config::ColCfg> {
    defs.iter()
        .map(|d| {
            saved
                .iter()
                .find(|c| c.id == d.id)
                .cloned()
                .unwrap_or(crate::config::ColCfg {
                    id: d.id.to_string(),
                    visible: d.default_visible,
                    width: None,
                })
        })
        .collect()
}

/// Cột đang hiện + độ rộng thực tế theo chiều ngang khả dụng.
fn resolve_cols(
    defs: &'static [ColDef],
    saved: &[crate::config::ColCfg],
    avail: f32,
) -> Vec<(&'static ColDef, f32)> {
    let cfg = merged_col_cfg(defs, saved);
    let mut out: Vec<(&'static ColDef, f32)> = Vec::new();
    let mut fixed_sum = 0.0f32;
    let mut flex_idx: Option<usize> = None;
    for (d, c) in defs.iter().zip(cfg.iter()) {
        if !c.visible {
            continue;
        }
        match c.width {
            Some(w) => {
                fixed_sum += w;
                out.push((d, w));
            }
            None if d.flex => {
                flex_idx = Some(out.len());
                out.push((d, d.default_w));
            }
            None => {
                fixed_sum += d.default_w;
                out.push((d, d.default_w));
            }
        }
    }
    if let Some(i) = flex_idx {
        let min_w = out[i].0.default_w;
        out[i].1 = (avail - fixed_sum).max(min_w);
    }
    out
}

/// Áp sự kiện kéo mép cột: (id, độ rộng mới) hoặc reset về mặc định.
fn apply_col_resize(
    saved: &mut Vec<crate::config::ColCfg>,
    defs: &[ColDef],
    events: Vec<(&'static str, Option<f32>)>,
) -> bool {
    if events.is_empty() {
        return false;
    }
    let mut merged = merged_col_cfg(defs, saved);
    for (id, w) in events {
        if let Some(c) = merged.iter_mut().find(|c| c.id == id) {
            c.width = w.map(|v| v.clamp(40.0, 700.0));
        }
    }
    *saved = merged;
    true
}

/// Vẽ tay các tay nắm kéo mép phải tiêu đề cột + ghi sự kiện kéo/reset.
/// Gọi trong ScrollArea sau khi sơn header; sự kiện áp sau closure.
fn header_resize_handles(
    ui: &mut egui::Ui,
    area_min_x: f32,
    head_top: f32,
    head_h: f32,
    cols: &[(&'static ColDef, f32)],
    xs: &[f32],
    events: &mut Vec<(&'static str, Option<f32>)>,
) {
    for (i, (d, w)) in cols.iter().enumerate() {
        let edge_x = area_min_x + xs[i] + w;
        let rect = egui::Rect::from_min_size(
            egui::pos2(edge_x - 3.0, head_top),
            egui::vec2(7.0, head_h),
        );
        let resp = ui.interact(
            rect,
            egui::Id::new(("col-resize", d.id, head_top as i32)),
            egui::Sense::click_and_drag(),
        );
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            ui.painter().line_segment(
                [
                    egui::pos2(edge_x, head_top),
                    egui::pos2(edge_x, head_top + head_h),
                ],
                egui::Stroke::new(2.0, Color32::from_rgb(0x3B, 0x82, 0xF6)),
            );
        }
        if resp.double_clicked() {
            events.push((d.id, None));
        } else if resp.dragged() {
            let delta = resp.drag_delta().x;
            if delta != 0.0 {
                events.push((d.id, Some(w + delta)));
            }
        }
    }
}

/// Bảng màu theo mockup đã duyệt (2026-12-15): nền navy sâu, bề mặt
/// thẻ sáng hơn một bậc, viền slate mờ, điểm nhấn xanh dương, đỏ cho
/// lỗi cuối. Áp cho cả hai theme qua Visuals để mọi widget egui
/// (nút, ô nhập, menu, checkbox) cùng một ngôn ngữ hình ảnh.
mod palette {
    use super::Color32;
    pub const BG: Color32 = Color32::from_rgb(0x0B, 0x12, 0x20);
    pub const SURFACE: Color32 = Color32::from_rgb(0x11, 0x1C, 0x33);
    pub const SURFACE_2: Color32 = Color32::from_rgb(0x16, 0x23, 0x3D);
    pub const BORDER: Color32 = Color32::from_rgb(0x1E, 0x29, 0x3B);
    pub const TEXT: Color32 = Color32::from_rgb(0xE2, 0xE8, 0xF0);
    pub const MUTED: Color32 = Color32::from_rgb(0x94, 0xA3, 0xB8);
    pub const ACCENT: Color32 = Color32::from_rgb(0x25, 0x63, 0xEB);
    pub const ACCENT_SOFT: Color32 = Color32::from_rgb(0x1D, 0x4E, 0xD8);
    pub const DANGER: Color32 = Color32::from_rgb(0xDC, 0x26, 0x26);
    pub const OK: Color32 = Color32::from_rgb(0x22, 0xC5, 0x5E);
}

fn apply_visuals(ctx: &egui::Context) {
    use palette::*;
    for (theme, mut v) in [
        (egui::Theme::Dark, egui::Visuals::dark()),
        (egui::Theme::Light, egui::Visuals::light()),
    ] {
        if theme == egui::Theme::Dark {
            v.panel_fill = BG;
            v.window_fill = SURFACE;
            v.faint_bg_color = SURFACE;
            v.extreme_bg_color = Color32::from_rgb(0x07, 0x0D, 0x18);
            v.code_bg_color = SURFACE;
            v.override_text_color = Some(TEXT);
            v.hyperlink_color = Color32::from_rgb(0x60, 0xA5, 0xFA);
            v.selection.bg_fill = ACCENT_SOFT;
            v.selection.stroke = egui::Stroke::new(1.0, Color32::WHITE);
            v.widgets.noninteractive.bg_fill = SURFACE;
            v.widgets.noninteractive.weak_bg_fill = SURFACE;
            v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, BORDER);
            v.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, MUTED);
            v.widgets.inactive.bg_fill = SURFACE_2;
            v.widgets.inactive.weak_bg_fill = SURFACE_2;
            v.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, BORDER);
            v.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, TEXT);
            v.widgets.hovered.bg_fill = Color32::from_rgb(0x1E, 0x2E, 0x4D);
            v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x1E, 0x2E, 0x4D);
            v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, Color32::from_rgb(0x33, 0x4A, 0x6B));
            v.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, Color32::WHITE);
            v.widgets.active.bg_fill = ACCENT;
            v.widgets.active.weak_bg_fill = ACCENT;
            v.widgets.active.bg_stroke = egui::Stroke::new(1.0, ACCENT);
            v.widgets.active.fg_stroke = egui::Stroke::new(1.0, Color32::WHITE);
            v.widgets.open.bg_fill = SURFACE_2;
            v.widgets.open.weak_bg_fill = SURFACE_2;
            v.widgets.open.bg_stroke = egui::Stroke::new(1.0, BORDER);
            v.widgets.open.fg_stroke = egui::Stroke::new(1.0, TEXT);
        }
        let r = egui::Rounding::same(7.0);
        v.widgets.noninteractive.rounding = r;
        v.widgets.inactive.rounding = r;
        v.widgets.hovered.rounding = r;
        v.widgets.active.rounding = r;
        v.widgets.open.rounding = r;
        v.window_rounding = egui::Rounding::same(10.0);
        v.menu_rounding = egui::Rounding::same(10.0);
        ctx.set_visuals_of(theme, v);
    }
    ctx.style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(6.0, 6.0);
        style.spacing.button_padding = egui::vec2(10.0, 4.0);
        style.spacing.interact_size.y = 24.0;
    });
}

/// Chip dạng viên thuốc như mockup: chọn = nền nhấn đặc chữ trắng,
/// chưa chọn = bề mặt thẻ viền mờ chữ dịu; hover sáng lên một bậc.
fn pill(ui: &mut egui::Ui, label: &str, selected: bool, accent: Color32) -> egui::Response {
    let dark = ui.visuals().dark_mode;
    let font = egui::FontId::proportional(12.5);
    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        font.clone(),
        Color32::WHITE,
    );
    let size = egui::vec2(galley.size().x + 20.0, 24.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let painter = ui.painter_at(rect);
    let (fill, fg, stroke) = if selected {
        (accent, Color32::WHITE, accent)
    } else if dark {
        (
            if resp.hovered() { palette::SURFACE_2 } else { palette::SURFACE },
            palette::MUTED,
            palette::BORDER,
        )
    } else {
        (
            if resp.hovered() { Color32::from_rgb(0xE2, 0xE8, 0xF0) } else { Color32::WHITE },
            Color32::from_rgb(0x47, 0x55, 0x69),
            Color32::from_rgb(0xCB, 0xD5, 0xE1),
        )
    };
    painter.rect(rect, egui::Rounding::same(7.0), fill, egui::Stroke::new(1.0, stroke));
    painter.text(rect.center(), egui::Align2::CENTER_CENTER, label, font, fg);
    resp
}

impl NhLogsApp {
    /// Menu Cột: đánh dấu hiện/ẩn từng cột của chế độ đang xem.
    fn render_col_menu(&mut self, ui: &mut egui::Ui) {
        let (defs, saved) = match self.mode {
            ViewMode::Requests => (REQ_COLS, &mut self.cfg.req_cols),
            ViewMode::Turns => (TURN_COLS, &mut self.cfg.turn_cols),
        };
        let mut merged = merged_col_cfg(defs, saved);
        let mut changed = false;
        ui.menu_button("Cột", |ui| {
            ui.label(RichText::new("Hiện / ẩn cột").strong());
            for (d, c) in defs.iter().zip(merged.iter_mut()) {
                if d.label.is_empty() {
                    continue;
                }
                if ui.checkbox(&mut c.visible, d.label).changed() {
                    changed = true;
                }
            }
            ui.separator();
            ui.label(
                RichText::new("Kéo mép tiêu đề cột để chỉnh rộng · bấm đúp mép về mặc định")
                    .size(11.0)
                    .color(ui.visuals().weak_text_color()),
            );
        });
        if changed {
            *saved = merged;
            self.state_dirty = true;
        }
    }

    fn render_table(&mut self, ui: &mut egui::Ui) {
        // v0.1.8 — bảng VẼ TAY bằng painter trên lưới tọa độ CỐ ĐỊNH:
        // header và mọi hàng dùng CHUNG một mảng độ lệch cột (xs) tính
        // một lần, từng ô sơn trong rect của nó với clip cứng. Không còn
        // layout ngang của egui trong hàng — thứ từng làm cột lệch nhau
        // giữa header/hàng và badge tràn ô (chủ phàn nàn nhiều lần).
        // Cột Đường đi chia 2 vùng cố định: [chữ ...][badge lỗi/drift]
        // — badge lỗi thành một cột con thẳng hàng ở mọi hàng.
        let avail = ui.available_width();
        // v0.1.22: cột hiện/ẩn + độ rộng kéo được (REQ_COLS); cột
        // Đường đi flex hấp thụ phần thừa trừ khi chủ đã kéo cố định.
        let cols = resolve_cols(REQ_COLS, &self.cfg.req_cols, avail);
        let widths: Vec<f32> = cols.iter().map(|(_, w)| *w).collect();
        const ROW_H: f32 = 25.0;
        const HEADER_H: f32 = 22.0;
        const PAD: f32 = 6.0;
        // Giới hạn vùng badge, luôn chừa chỗ cho chữ đường đi.
        const BADGE_ZONE: f32 = 184.0;
        let total_w: f32 = widths.iter().sum::<f32>().max(avail);
        let mut xs = vec![0.0f32; widths.len() + 1];
        for i in 0..widths.len() {
            xs[i + 1] = xs[i] + widths[i];
        }
        let mut resize_events: Vec<(&'static str, Option<f32>)> = Vec::new();
        let dark = ui.visuals().dark_mode;
        let text_color = ui.visuals().text_color();
        let sep_color = ui.visuals().widgets.noninteractive.bg_stroke.color;
        let mut clicked: Option<usize> = None;
        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
            // v0.1.13: chế độ thu nhỏ chỉ vẽ 3 hàng đầu tiên.
            let row_count = if self.mini_mode {
                self.items.len().min(3)
            } else {
                self.items.len()
            };
            // Mini v2 (chủ sửa 2026-12-09 22:56): KHÔNG header — ẩn hết
            // tất cả, chỉ còn đúng 3 hàng trong bảng.
            let header_h = if self.mini_mode { 0.0 } else { HEADER_H };
            let lead = if self.mini_mode { 0.0 } else { 1.0 };
            let total_h = header_h + lead + row_count as f32 * (ROW_H + 1.0);
            let (area, _) = ui.allocate_exact_size(egui::vec2(total_w, total_h), egui::Sense::hover());
            let painter = ui.painter_at(area);
            // v0.1.9: MỘT cỡ chữ 12 cho toàn bảng (header, mọi cột, badge)
            // — chủ phàn nàn "chữ to chữ bé" giữa các cột ở bản cũ.
            let font_head = egui::FontId::proportional(12.0);
            let font_cell = egui::FontId::proportional(12.0);
            let font_small = egui::FontId::proportional(12.0);
            let font_mono = egui::FontId::monospace(12.0);
            let font_mono_s = egui::FontId::monospace(12.0);
            let left = |cell: &egui::Rect| egui::pos2(cell.min.x + PAD, cell.center().y);
            let right = |cell: &egui::Rect| egui::pos2(cell.max.x - PAD, cell.center().y);
            let cell_of = |row: &egui::Rect, i: usize| {
                egui::Rect::from_min_size(
                    egui::pos2(area.min.x + xs[i], row.min.y),
                    egui::vec2(widths[i], row.height()),
                )
            };
            let cell_of_id = |row: &egui::Rect, id: &str| -> Option<egui::Rect> {
                cols.iter()
                    .position(|(d, _)| d.id == id)
                    .map(|i| cell_of(row, i))
            };
            // ---- Header (cùng xs với mọi hàng; mini thì bỏ hẳn) ----
            if !self.mini_mode {
                let head_row = egui::Rect::from_min_size(area.min, egui::vec2(total_w, HEADER_H));
                for (i, (d, _)) in cols.iter().enumerate() {
                    let cell = cell_of(&head_row, i);
                    let cp = painter.with_clip_rect(cell);
                    if d.right {
                        cp.text(right(&cell), egui::Align2::RIGHT_CENTER, d.label, font_head.clone(), text_color);
                    } else {
                        cp.text(left(&cell), egui::Align2::LEFT_CENTER, d.label, font_head.clone(), text_color);
                    }
                }
                header_resize_handles(ui, area.min.x, area.min.y, HEADER_H, &cols, &xs, &mut resize_events);
                let sep_y = area.min.y + HEADER_H + 0.5;
                painter.line_segment(
                    [egui::pos2(area.min.x, sep_y), egui::pos2(area.min.x + total_w, sep_y)],
                    egui::Stroke::new(1.0, sep_color),
                );
            }
            // ---- Hàng dữ liệu ----
            let pointer_pos = ui.input(|inp| inp.pointer.hover_pos());
            let mut tooltip: Option<String> = None;
            let mut tip_check = |cell: egui::Rect, text: String, tooltip: &mut Option<String>| {
                if tooltip.is_none() {
                    if let Some(p) = pointer_pos {
                        if cell.contains(p) && !text.is_empty() {
                            *tooltip = Some(text);
                        }
                    }
                }
            };
            for (idx, item) in self.items.iter().enumerate().take(row_count) {
                let top = area.min.y + header_h + lead + idx as f32 * (ROW_H + 1.0);
                let row = egui::Rect::from_min_size(egui::pos2(area.min.x, top), egui::vec2(total_w, ROW_H));
                let is_final_error = item.outcome_category == "final_error";
                let is_selected = self.selected == Some(idx);
                let fill = if is_selected {
                    match (self.cfg.selection_mode, dark) {
                        (SelectionMode::StickyRow, true) => Color32::from_rgb(0x1E, 0x46, 0x8A),
                        (SelectionMode::StickyRow, false) => Color32::from_rgb(0xBF, 0xDB, 0xFE),
                        (SelectionMode::FixedPos, true) => Color32::from_rgb(0x17, 0x25, 0x54),
                        (SelectionMode::FixedPos, false) => Color32::from_rgb(0xEF, 0xF6, 0xFF),
                    }
                } else if is_final_error {
                    if dark { Color32::from_rgb(0x2A, 0x12, 0x15) } else { Color32::from_rgb(0xFE, 0xF2, 0xF2) }
                } else {
                    Color32::TRANSPARENT
                };
                if fill != Color32::TRANSPARENT {
                    painter.rect_filled(row, egui::Rounding::ZERO, fill);
                }
                let cy = row.center().y;
                // 1. Thời gian
                {
                    let cell = match cell_of_id(&row, "time") { Some(c) => c, None => egui::Rect::NOTHING };
                    painter.with_clip_rect(cell).text(left(&cell), egui::Align2::LEFT_CENTER, format::format_time_line(item.timestamp), font_mono.clone(), text_color);
                }
                // 2. Loại (badge)
                {
                    let cell = match cell_of_id(&row, "kind") { Some(c) => c, None => egui::Rect::NOTHING };
                    let v = badge::chain_variant(&item.request_type);
                    let (bg, fg) = chain_colors(v, dark);
                    badge_paint_at(&painter.with_clip_rect(cell), ui, egui::pos2(cell.min.x + PAD, cy), badge::chain_label(&item.request_type), bg, fg);
                }
                // 3. Client (badge)
                {
                    let cell = match cell_of_id(&row, "client") { Some(c) => c, None => egui::Rect::NOTHING };
                    let full: &str = if item.client_label.is_empty() { &item.client_id } else { &item.client_label };
                    let short = format::truncate_middle(full, 16, 7, 5);
                    let (bg, fg) = variant_colors(BadgeVariant::Info, dark);
                    badge_paint_at(&painter.with_clip_rect(cell), ui, egui::pos2(cell.min.x + PAD, cy), &short, bg, fg);
                    tip_check(cell, full.to_string(), &mut tooltip);
                }
                // 4. Model
                {
                    let cell = match cell_of_id(&row, "model") { Some(c) => c, None => egui::Rect::NOTHING };
                    let m: &str = if item.model_id.is_empty() { "—" } else { &item.model_id };
                    let shown = elide_to_width(ui, m, font_mono_s.clone(), cell.width() - PAD * 2.0);
                    painter.with_clip_rect(cell).text(left(&cell), egui::Align2::LEFT_CENTER, shown, font_mono_s.clone(), text_color);
                    tip_check(cell, item.model_id.clone(), &mut tooltip);
                }
                // 5. Giao thức (badge)
                {
                    let cell = match cell_of_id(&row, "proto") { Some(c) => c, None => egui::Rect::NOTHING };
                    match proto_badge_label(item) {
                        Some(l) => {
                            let bridged = l.contains('→') && !l.ends_with("→—");
                            let (bg, fg) = variant_colors(if bridged { BadgeVariant::Info } else { BadgeVariant::Neutral }, dark);
                            badge_paint_at(&painter.with_clip_rect(cell), ui, egui::pos2(cell.min.x + PAD, cy), &l, bg, fg);
                        }
                        None => {
                            painter.with_clip_rect(cell).text(left(&cell), egui::Align2::LEFT_CENTER, "—", font_small.clone(), text_color);
                        }
                    }
                }
                // 6. Đường đi / Nguồn lỗi: [chữ ...][badge cố định]
                {
                    let cell = match cell_of_id(&row, "path") { Some(c) => c, None => egui::Rect::NOTHING };
                    let cp = painter.with_clip_rect(cell);
                    let hops = badge::parse_hops(&item.path_summary, is_final_error);
                    let mut path_text = badge::path_display(&hops);
                    if let Some(chip) = crate::models::session_limit_chip(item) {
                        path_text.push_str("  ·  ");
                        path_text.push_str(&chip);
                    }
                    let err_badge = badge::error_stage_badge(&item.outcome_category, item.status_code, item.final_error_class.as_deref(), &item.final_error_message);
                    let drift_label = if item.drift_count.unwrap_or(0) > 0 {
                        Some(format!("⚠ Wire ({})", item.drift_count.unwrap_or(0)))
                    } else {
                        None
                    };
                    // v0.1.11: vùng badge cố định CHỈ trừ khi hàng thật
                    // sự có badge — hàng không badge (đa số: success)
                    // cho chữ dùng toàn bộ ô. Bản trước trừ 232px vô
                    // điều kiện nên đường đi bị cắt còn "XING-2 …" ở
                    // mọi hàng dù bên phải trống trơn (chủ chụp ảnh
                    // gửi 2026-12-09 21:00).
                    let has_badge = err_badge.is_some() || drift_label.is_some();
                    let text_zone = if has_badge {
                        (cell.width() - PAD * 2.0 - BADGE_ZONE.min(cell.width() * 0.6)).max(36.0)
                    } else {
                        (cell.width() - PAD * 2.0).max(50.0)
                    };
                    let shown = elide_to_width(ui, &path_text, font_cell.clone(), text_zone);
                    let color = if is_final_error {
                        if dark { Color32::from_rgb(0xF8, 0x71, 0x71) } else { Color32::from_rgb(0xB9, 0x1C, 0x1C) }
                    } else {
                        text_color
                    };
                    cp.text(left(&cell), egui::Align2::LEFT_CENTER, shown, font_cell.clone(), color);
                    let mut bx = cell.min.x + PAD + text_zone + 8.0;
                    if let Some(b) = &err_badge {
                        let (bg, fg) = variant_colors(b.variant, dark);
                        bx += badge_paint_at(&cp, ui, egui::pos2(bx, cy), &b.label, bg, fg) + 5.0;
                    }
                    if let Some(dl) = &drift_label {
                        let (bg, fg) = variant_colors(BadgeVariant::Warning, dark);
                        badge_paint_at(&cp, ui, egui::pos2(bx, cy), dl, bg, fg);
                    }
                    let tip = if item.final_error_message.is_empty() {
                        item.path_summary.clone()
                    } else {
                        format!("{}\n{}", item.path_summary, item.final_error_message)
                    };
                    tip_check(cell, tip, &mut tooltip);
                }
                // 6b. Session (v0.1.22 — chủ báo thiếu cột session id)
                {
                    let cell = match cell_of_id(&row, "session") { Some(c) => c, None => egui::Rect::NOTHING };
                    if cell.width() > 0.0 {
                        let shown = elide_to_width(ui, &item.session_id, font_mono_s.clone(), cell.width() - PAD * 2.0);
                        painter.with_clip_rect(cell).text(left(&cell), egui::Align2::LEFT_CENTER, shown, font_mono_s.clone(), text_color);
                        tip_check(cell, item.session_id.clone(), &mut tooltip);
                    }
                }
                // 6c. Turn (mặc định ẩn)
                {
                    let cell = match cell_of_id(&row, "turn") { Some(c) => c, None => egui::Rect::NOTHING };
                    if cell.width() > 0.0 {
                        let shown = elide_to_width(ui, &item.turn_id, font_mono_s.clone(), cell.width() - PAD * 2.0);
                        painter.with_clip_rect(cell).text(left(&cell), egui::Align2::LEFT_CENTER, shown, font_mono_s.clone(), text_color);
                        tip_check(cell, item.turn_id.clone(), &mut tooltip);
                    }
                }
                // 7. Tokens / Cache — căn phải
                {
                    let cell = match cell_of_id(&row, "tokens") { Some(c) => c, None => egui::Rect::NOTHING };
                    painter.with_clip_rect(cell).text(right(&cell), egui::Align2::RIGHT_CENTER, format::token_breakdown_text(item), font_small.clone(), text_color);
                    tip_check(cell, format!("Input: {} · Output: {} · Cache: {}", format::format_number(item.input_tokens), format::format_number(item.output_tokens), format::format_number(item.cached_tokens)), &mut tooltip);
                }
                // 8. Độ trễ — căn phải
                {
                    let cell = match cell_of_id(&row, "latency") { Some(c) => c, None => egui::Rect::NOTHING };
                    painter.with_clip_rect(cell).text(right(&cell), egui::Align2::RIGHT_CENTER, format::format_duration_ms(item.latency_ms), font_small.clone(), text_color);
                }
                // 9. Chi phí — căn phải
                {
                    let cell = match cell_of_id(&row, "cost") { Some(c) => c, None => egui::Rect::NOTHING };
                    painter.with_clip_rect(cell).text(right(&cell), egui::Align2::RIGHT_CENTER, format::format_vnd(item.cost_vnd), font_small.clone(), text_color);
                }
                // 10. Tags (badge nối tiếp, clip ở mép ô)
                {
                    let cell = match cell_of_id(&row, "tags") { Some(c) => c, None => egui::Rect::NOTHING };
                    let cp = painter.with_clip_rect(cell);
                    let mut tx = cell.min.x + PAD;
                    for t in &item.tags {
                        let (bg, fg) = variant_colors(BadgeVariant::Neutral, dark);
                        tx += badge_paint_at(&cp, ui, egui::pos2(tx, cy), &t.tag, bg, fg) + 4.0;
                    }
                }
                // Tương tác hàng: click mở chi tiết, cuộn tới hàng chọn
                let resp = ui.interact(row, egui::Id::new(("req-row", idx)), egui::Sense::click());
                if resp.clicked() {
                    clicked = Some(idx);
                }
                if is_selected && self.reveal_selected {
                    resp.scroll_to_me(Some(egui::Align::Center));
                }
                let by = row.max.y + 0.5;
                painter.line_segment(
                    [egui::pos2(area.min.x, by), egui::pos2(area.min.x + total_w, by)],
                    egui::Stroke::new(1.0, sep_color),
                );
            }
            if let Some(tip) = tooltip {
                paint_table_tooltip(ui, &tip, pointer_pos, text_color);
            }
        });
        if apply_col_resize(&mut self.cfg.req_cols, REQ_COLS, resize_events) {
            self.state_dirty = true;
        }
        // Cờ reveal chỉ sống đúng một frame render (v0.1.14).
        self.reveal_selected = false;
        if let Some(idx) = clicked.filter(|_| !self.mini_mode) {
            self.select_request(idx, true);
        }
    }

    fn render_turns(&mut self, ui: &mut egui::Ui) {
        // v0.1.21 — hàng Lượt vẽ tay bằng painter trên lưới tọa độ CỐ
        // ĐỊNH như bảng Requests (v0.1.8). Trước đó hàng Lượt dựng bằng
        // layout ngang của egui: mỗi phần tử bắt đầu ngay sau phần tử
        // trước nên badge client dài/ngắn khác nhau đẩy mọi cột sau lệch
        // theo từng hàng (ảnh chụp 2026-12-14: turn/session/Loại/Giao
        // thức/Tokens/badge lỗi không thẳng cột nào). Header và mọi hàng
        // dùng chung một mảng xs; vùng mở rộng giữ widget thường.
        let mut toggle: Option<LogTurnItem> = None;
        let mut load_more: Option<LogTurnItem> = None;
        let mut open_child: Option<String> = None;
        let dark = ui.visuals().dark_mode;
        let text_color = ui.visuals().text_color();
        let sep_color = ui.visuals().widgets.noninteractive.bg_stroke.color;
        let avail = ui.available_width();
        // v0.1.22: cột hiện/ẩn + độ rộng kéo được (TURN_COLS).
        let cols = resolve_cols(TURN_COLS, &self.cfg.turn_cols, avail);
        let widths: Vec<f32> = cols.iter().map(|(_, w)| *w).collect();
        const ROW_H: f32 = 25.0;
        const HEADER_H: f32 = 22.0;
        const PAD: f32 = 6.0;
        let total_w: f32 = widths.iter().sum::<f32>().max(avail);
        let mut xs = vec![0.0f32; widths.len() + 1];
        for i in 0..widths.len() {
            xs[i + 1] = xs[i] + widths[i];
        }
        let mut resize_events: Vec<(&'static str, Option<f32>)> = Vec::new();
        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let font = egui::FontId::proportional(12.0);
            let font_mono = egui::FontId::monospace(12.0);
            let pointer_pos = ui.input(|inp| inp.pointer.hover_pos());
            let mut tooltip: Option<String> = None;
            // ---- Header (cùng xs với mọi hàng) ----
            {
                let (area, _) = ui.allocate_exact_size(egui::vec2(total_w, HEADER_H + 1.0), egui::Sense::hover());
                let painter = ui.painter_at(area);
                let head_row = egui::Rect::from_min_size(area.min, egui::vec2(total_w, HEADER_H));
                for (i, (d, _)) in cols.iter().enumerate() {
                    if d.label.is_empty() {
                        continue;
                    }
                    let cell = egui::Rect::from_min_size(
                        egui::pos2(area.min.x + xs[i], head_row.min.y),
                        egui::vec2(widths[i], HEADER_H),
                    );
                    let cp = painter.with_clip_rect(cell);
                    if d.right {
                        cp.text(
                            egui::pos2(cell.max.x - PAD, cell.center().y),
                            egui::Align2::RIGHT_CENTER,
                            d.label,
                            font.clone(),
                            text_color,
                        );
                    } else {
                        cp.text(
                            egui::pos2(cell.min.x + PAD, cell.center().y),
                            egui::Align2::LEFT_CENTER,
                            d.label,
                            font.clone(),
                            text_color,
                        );
                    }
                }
                header_resize_handles(ui, area.min.x, area.min.y, HEADER_H, &cols, &xs, &mut resize_events);
                let sep_y = area.min.y + HEADER_H + 0.5;
                painter.line_segment(
                    [egui::pos2(area.min.x, sep_y), egui::pos2(area.min.x + total_w, sep_y)],
                    egui::Stroke::new(1.0, sep_color),
                );
            }
            for (idx, turn) in self.turns.iter().enumerate() {
                let key = turn_key(turn);
                let is_error = turn.turn_status == "error";
                let fill = if is_error {
                    if dark { Color32::from_rgb(0x2A, 0x12, 0x15) } else { Color32::from_rgb(0xFE, 0xF2, 0xF2) }
                } else {
                    Color32::TRANSPARENT
                };
                let expanded = self.expanded_turn.as_deref() == Some(key.as_str());
                let turn_pct = turn.cache_pct.or_else(|| format::calc_cache_pct(turn.input_tokens, turn.cached_tokens));
                let (area, _) = ui.allocate_exact_size(egui::vec2(total_w, ROW_H + 1.0), egui::Sense::hover());
                let painter = ui.painter_at(area);
                let row = egui::Rect::from_min_size(area.min, egui::vec2(total_w, ROW_H));
                if fill != Color32::TRANSPARENT {
                    painter.rect_filled(row, egui::Rounding::ZERO, fill);
                }
                let cy = row.center().y;
                let cell_of = |i: usize| {
                    egui::Rect::from_min_size(
                        egui::pos2(area.min.x + xs[i], row.min.y),
                        egui::vec2(widths[i], ROW_H),
                    )
                };
                let cell_of_id = |id: &str| -> egui::Rect {
                    cols.iter()
                        .position(|(d, _)| d.id == id)
                        .map(|i| cell_of(i))
                        .unwrap_or(egui::Rect::NOTHING)
                };
                let mut tip_check = |cell: egui::Rect, text: String, tooltip: &mut Option<String>| {
                    if tooltip.is_none() {
                        if let Some(p) = pointer_pos {
                            if cell.contains(p) && !text.is_empty() {
                                *tooltip = Some(text);
                            }
                        }
                    }
                };
                // 0. Nút mở/thu gọn (vẽ tay, interact riêng)
                {
                    let cell = cell_of_id("toggle");
                    let btn = egui::Rect::from_min_size(
                        egui::pos2(cell.min.x + PAD, cy - 9.0),
                        egui::vec2(cell.width() - PAD * 2.0, 18.0),
                    );
                    let resp = ui.interact(btn, egui::Id::new(("turn-toggle", idx)), egui::Sense::click());
                    let bg = if resp.hovered() {
                        ui.visuals().widgets.hovered.bg_fill
                    } else {
                        ui.visuals().widgets.inactive.bg_fill
                    };
                    painter.rect_filled(btn, egui::Rounding::same(4.0), bg);
                    painter.text(
                        btn.center(),
                        egui::Align2::CENTER_CENTER,
                        if expanded { "Thu gọn" } else { "Mở rộng" },
                        font.clone(),
                        text_color,
                    );
                    if resp.clicked() {
                        toggle = Some(turn.clone());
                    }
                }
                // 1. Thời gian
                {
                    let cell = cell_of_id("time");
                    painter.with_clip_rect(cell).text(
                        egui::pos2(cell.min.x + PAD, cy),
                        egui::Align2::LEFT_CENTER,
                        format::format_time_line(turn.started_at),
                        font_mono.clone(),
                        text_color,
                    );
                }
                // 2. Client (badge)
                {
                    let cell = cell_of_id("client");
                    let full: &str = if turn.client_label.is_empty() { &turn.client_id } else { &turn.client_label };
                    let short = format::truncate_middle(full, 16, 7, 5);
                    let (bg, fg) = variant_colors(BadgeVariant::Info, dark);
                    badge_paint_at(&painter.with_clip_rect(cell), ui, egui::pos2(cell.min.x + PAD, cy), &short, bg, fg);
                    tip_check(cell, full.to_string(), &mut tooltip);
                }
                // 3. Turn / Session (cắt theo pixel, tooltip đầy đủ)
                {
                    let cell = cell_of_id("turn_session");
                    let text = format!(
                        "{} · session {}",
                        format::truncate_middle(&turn.turn_id, 18, 10, 6),
                        format::truncate_middle(&turn.session_id, 16, 7, 5)
                    );
                    let shown = elide_to_width(ui, &text, font_mono.clone(), cell.width() - PAD * 2.0);
                    painter.with_clip_rect(cell).text(
                        egui::pos2(cell.min.x + PAD, cy),
                        egui::Align2::LEFT_CENTER,
                        shown,
                        font_mono.clone(),
                        text_color,
                    );
                    tip_check(cell, format!("turn {} · session {}", turn.turn_id, turn.session_id), &mut tooltip);
                }
                // 3b. Session / Turn riêng (mặc định ẩn)
                {
                    let cell = cell_of_id("session");
                    if cell.width() > 0.0 {
                        let shown = elide_to_width(ui, &turn.session_id, font_mono.clone(), cell.width() - PAD * 2.0);
                        painter.with_clip_rect(cell).text(egui::pos2(cell.min.x + PAD, cy), egui::Align2::LEFT_CENTER, shown, font_mono.clone(), text_color);
                        tip_check(cell, turn.session_id.clone(), &mut tooltip);
                    }
                    let cell = cell_of_id("turn");
                    if cell.width() > 0.0 {
                        let shown = elide_to_width(ui, &turn.turn_id, font_mono.clone(), cell.width() - PAD * 2.0);
                        painter.with_clip_rect(cell).text(egui::pos2(cell.min.x + PAD, cy), egui::Align2::LEFT_CENTER, shown, font_mono.clone(), text_color);
                        tip_check(cell, turn.turn_id.clone(), &mut tooltip);
                    }
                }
                // 4. Số request
                {
                    let cell = cell_of_id("requests");
                    painter.with_clip_rect(cell).text(
                        egui::pos2(cell.min.x + PAD, cy),
                        egui::Align2::LEFT_CENTER,
                        format!("{} request", format::format_number(turn.request_count)),
                        font.clone(),
                        text_color,
                    );
                }
                // 5. Loại (badge nối tiếp, clip ở mép ô)
                {
                    let cell = cell_of_id("kind");
                    let cp = painter.with_clip_rect(cell);
                    let mut bx = cell.min.x + PAD;
                    for rt in &turn.request_types {
                        let v = badge::chain_variant(rt);
                        let (bg, fg) = chain_colors(v, dark);
                        bx += badge_paint_at(&cp, ui, egui::pos2(bx, cy), badge::chain_label(rt), bg, fg) + 4.0;
                    }
                }
                // 6. Giao thức (badge)
                {
                    let cell = cell_of_id("proto");
                    match proto_badge_label_turn(turn) {
                        Some(l) => {
                            let bridged = l.contains('→') && !l.ends_with("→—");
                            let (bg, fg) = variant_colors(if bridged { BadgeVariant::Info } else { BadgeVariant::Neutral }, dark);
                            badge_paint_at(&painter.with_clip_rect(cell), ui, egui::pos2(cell.min.x + PAD, cy), &l, bg, fg);
                        }
                        None => {
                            painter.with_clip_rect(cell).text(
                                egui::pos2(cell.min.x + PAD, cy),
                                egui::Align2::LEFT_CENTER,
                                "—",
                                font.clone(),
                                text_color,
                            );
                        }
                    }
                }
                // 7. Tokens / Cache — căn phải
                {
                    let cell = cell_of_id("tokens");
                    painter.with_clip_rect(cell).text(
                        egui::pos2(cell.max.x - PAD, cy),
                        egui::Align2::RIGHT_CENTER,
                        format!(
                            "In {} | Out {} | Cache {} | {}",
                            format::format_tokens(turn.input_tokens),
                            format::format_tokens(turn.output_tokens),
                            format::format_tokens(turn.cached_tokens),
                            format::format_pct(turn_pct, 0)
                        ),
                        font.clone(),
                        text_color,
                    );
                    tip_check(
                        cell,
                        format!(
                            "Input: {} · Output: {} · Cache: {}",
                            format::format_number(turn.input_tokens),
                            format::format_number(turn.output_tokens),
                            format::format_number(turn.cached_tokens)
                        ),
                        &mut tooltip,
                    );
                }
                // 8. Chi phí — căn phải
                {
                    let cell = cell_of_id("cost");
                    painter.with_clip_rect(cell).text(
                        egui::pos2(cell.max.x - PAD, cy),
                        egui::Align2::RIGHT_CENTER,
                        format::format_vnd(turn.cost_vnd),
                        font.clone(),
                        text_color,
                    );
                }
                // 9. Độ trễ — căn phải
                {
                    let cell = cell_of_id("latency");
                    let text = match turn.latency_ms {
                        Some(lat) => format::format_duration_ms(lat),
                        None => "—".to_string(),
                    };
                    painter.with_clip_rect(cell).text(
                        egui::pos2(cell.max.x - PAD, cy),
                        egui::Align2::RIGHT_CENTER,
                        text,
                        font.clone(),
                        text_color,
                    );
                }
                // 10. Nguồn lỗi + Wire (badge tại x cố định của cột)
                {
                    let cell = cell_of_id("error");
                    let cp = painter.with_clip_rect(cell);
                    let mut bx = cell.min.x + PAD;
                    if let Some(b) = badge::turn_error_stage_badge(turn) {
                        let (bg, fg) = variant_colors(b.variant, dark);
                        bx += badge_paint_at(&cp, ui, egui::pos2(bx, cy), &b.label, bg, fg) + 5.0;
                        tip_check(cell, b.title.clone(), &mut tooltip);
                    }
                    if turn.drift_count.unwrap_or(0) > 0 {
                        let (bg, fg) = variant_colors(BadgeVariant::Warning, dark);
                        badge_paint_at(&cp, ui, egui::pos2(bx, cy), &format!("⚠ Wire ({})", turn.drift_count.unwrap_or(0)), bg, fg);
                    }
                }
                // 11. Tags (badge nối tiếp, clip ở mép ô)
                {
                    let cell = cell_of_id("tags");
                    let cp = painter.with_clip_rect(cell);
                    let mut tx = cell.min.x + PAD;
                    for t in &turn.tags {
                        let (bg, fg) = variant_colors(BadgeVariant::Neutral, dark);
                        tx += badge_paint_at(&cp, ui, egui::pos2(tx, cy), &t.tag, bg, fg) + 4.0;
                    }
                }
                let by = row.max.y + 0.5;
                painter.line_segment(
                    [egui::pos2(area.min.x, by), egui::pos2(area.min.x + total_w, by)],
                    egui::Stroke::new(1.0, sep_color),
                );
                // Bấm cả hàng = mở/thu gọn lượt (nút Mở rộng vẫn giữ);
                // nút đã đặt toggle thì không đặt lại để tránh mở-rồi-đóng.
                let row_resp = ui.interact(row, egui::Id::new(("turn-row", idx)), egui::Sense::click());
                if row_resp.clicked() && toggle.is_none() {
                    toggle = Some(turn.clone());
                }
                if expanded {
                    // vùng mở rộng: dòng tổng lượt + request con nạp đợt 10
                    let cache_txt = format::format_pct(turn_pct, 0);
                    ui.label(RichText::new(format!(
                        "Tổng lượt: {} request · In {} · Cache {} ({}) · Out {} · Chi phí {}",
                        format::format_number(turn.request_count),
                        format::format_number(turn.input_tokens),
                        format::format_number(turn.cached_tokens),
                        cache_txt,
                        format::format_number(turn.output_tokens),
                        format::format_vnd(turn.cost_vnd)
                    )).size(12.0).color(ui.visuals().weak_text_color()));
                    if let Some(entry) = self.turn_children.get(&key) {
                        for child in &entry.items {
                            let cfe = child.outcome_category == "final_error";
                            let child_row = ui.horizontal(|ui| {
                                ui.add_space(24.0);
                                let (ct, _) = format::format_time_parts(child.timestamp);
                                ui.label(RichText::new(ct).size(12.0));
                                let hops = badge::parse_hops(&child.path_summary, cfe);
                                ui.label(RichText::new(badge::path_display(&hops)).size(12.0));
                                if let Some(b) = badge::error_stage_badge(&child.outcome_category, child.status_code, child.final_error_class.as_deref(), &child.final_error_message) {
                                    badge_ui(ui, &b.label, b.variant, &b.title);
                                }
                                ui.label(RichText::new(format::token_breakdown_text(child)).size(12.0));
                                ui.label(format::format_vnd(child.cost_vnd));
                                if ui.small_button("Chi tiết").clicked() {
                                    open_child = Some(child.request_id.clone());
                                }
                            });
                            // Bấm cả hàng request con = mở panel chi tiết.
                            let child_resp = ui.interact(
                                child_row.response.rect,
                                egui::Id::new(("turn-child", &child.request_id)),
                                egui::Sense::click(),
                            );
                            if child_resp.clicked() {
                                open_child = Some(child.request_id.clone());
                            }
                        }
                        if let Some(e) = &entry.error {
                            ui.colored_label(Color32::from_rgb(0xDC, 0x26, 0x26), format!("Lỗi tải request con: {e}"));
                        }
                        let remaining = crate::models::turn_next_batch(entry.items.len() as i64, entry.total);
                        if entry.loading {
                            ui.label("Đang tải request con…");
                        } else if remaining > 0 {
                            let total_left = entry.total - entry.items.len() as i64;
                            if ui.button(format!("Hiện thêm {} (còn {})", remaining, total_left)).clicked() {
                                load_more = Some(turn.clone());
                            }
                        }
                    } else {
                        ui.label("Đang tải request con…");
                    }
                }
            }
            if let Some(tip) = tooltip {
                paint_table_tooltip(ui, &tip, pointer_pos, text_color);
            }
        });
        if apply_col_resize(&mut self.cfg.turn_cols, TURN_COLS, resize_events) {
            self.state_dirty = true;
        }
        if let Some(turn) = toggle {
            let key = turn_key(&turn);
            if self.expanded_turn.as_deref() == Some(key.as_str()) {
                self.expanded_turn = None;
            } else {
                self.expanded_turn = Some(key);
                if !self.turn_children.contains_key(&turn_key(&turn)) {
                    self.load_turn_children(&turn, 0);
                }
            }
        }
        if let Some(turn) = load_more {
            let offset = self
                .turn_children
                .get(&turn_key(&turn))
                .map(|e| e.items.len() as i64)
                .unwrap_or(0);
            self.load_turn_children(&turn, offset);
        }
        if let Some(id) = open_child {
            self.open_detail(&id);
        }
    }
}

impl NhLogsApp {
    /// Panel chi tiết dính phải (SPEC §6): bảng trái thu nhỏ khi mở.
    fn render_detail_panel(&mut self, ctx: &egui::Context) {
        if self.panel.is_none() {
            return;
        }
        let mut close = false;
        let mut filter_leg: Option<String> = None;
        let mut open_webui = false;
        let mut tag_add: Option<String> = None;
        let mut tag_remove: Option<String> = None;
        let mut copy_text: Option<String> = None;
        let tags_snapshot = self.all_tags.clone();
        let translations_snapshot = self.translations.clone();
        let translate_provider = format!(
            "{}:{}",
            self.cfg.translate_provider, self.cfg.translate_ai_protocol
        );
        let mut translate_req: Option<String> = None;

        // v0.1.22: panel chi tiết DÍNH PHẢI (SidePanel) — mở ra thì
        // bảng trái thu nhỏ, hai panel liền nhau theo chiều ngang;
        // kéo vách ngăn đổi tỉ lệ, độ rộng được nhớ (mặc định 460 —
        // bản phủ 640 cũ chủ chê quá khổ 2026-12-15).
        let default_w = self.cfg.detail_width.clamp(380.0, 1000.0);
        let resp = egui::SidePanel::right("detail_panel")
            .frame(
                egui::Frame::none()
                    .fill(if ctx.style().visuals.dark_mode {
                        palette::SURFACE
                    } else {
                        Color32::WHITE
                    })
                    .inner_margin(egui::Margin::same(12.0)),
            )
            .resizable(true)
            .default_width(default_w)
            .width_range(380.0..=1000.0)
            .show(ctx, |ui| {
                        let dark = ui.visuals().dark_mode;
                        let panel = self.panel.as_mut().unwrap();
                        ui.horizontal(|ui| {
                            ui.heading("Chi tiết request");
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.button("× Đóng (Esc)").clicked() {
                                    close = true;
                                }
                            });
                        });
                        ui.separator();
                        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                            if panel.detail.is_none() {
                                ui.label("Đang tải chi tiết…");
                                return;
                            }
                            let item = panel.detail.as_ref().unwrap().clone();
                            // --- Đầu panel (§6.2) ---
                            ui.horizontal_wrapped(|ui| {
                                chain_badge(ui, &item.request_type);
                                let full: &str = if item.client_label.is_empty() { &item.client_id } else { &item.client_label };
                                badge_ui(ui, full, BadgeVariant::Info, full);
                                if let Some(l) = proto_badge_label(&item) {
                                    badge_ui(ui, &l, BadgeVariant::Info, "");
                                }
                                badge_ui(ui, &format!("HTTP {}", item.status_code), if item.status_code >= 400 { BadgeVariant::Error } else { BadgeVariant::Success }, "");
                                if let Some(b) = badge::error_stage_badge(&item.outcome_category, item.status_code, item.final_error_class.as_deref(), &item.final_error_message) {
                                    badge_ui(ui, &b.label, b.variant, &b.title);
                                }
                            });
                            ui.label(RichText::new(if item.model_id.is_empty() { "—".to_string() } else { item.model_id.clone() }).monospace().size(12.0));
                            let trace_id = item
                                .trace_id
                                .clone()
                                .or_else(|| panel.diag.as_ref().and_then(|d| d.trace_id.clone()))
                                .unwrap_or_default();
                            // --- Thông tin định danh + sao chép (§6.6) ---
                            egui::Grid::new("detail_info").num_columns(3).spacing([8.0, 3.0]).show(ui, |ui| {
                                ui.label("request_id");
                                ui.label(RichText::new(item.request_id.as_str()).monospace().size(11.0));
                                if ui.small_button("Sao chép").clicked() {
                                    copy_text = Some(item.request_id.clone());
                                }
                                ui.end_row();
                                ui.label("trace_id");
                                ui.label(RichText::new(if trace_id.is_empty() { "—" } else { trace_id.as_str() }).monospace().size(11.0));
                                if ui.add_enabled(!trace_id.is_empty(), egui::Button::new("Sao chép").small()).clicked() {
                                    copy_text = Some(trace_id.clone());
                                }
                                ui.end_row();
                                ui.label("session / turn");
                                ui.label(RichText::new(format!("{} / {}", item.session_id, item.turn_id)).monospace().size(11.0));
                                ui.label("");
                                ui.end_row();
                                let (t, d) = format::format_time_parts(item.timestamp);
                                ui.label("Thời gian");
                                ui.label(format!("{t} · {d}"));
                                ui.label("");
                                ui.end_row();
                                ui.label("Độ trễ · Chi phí");
                                ui.label(format!(
                                    "{} · {}",
                                    format::format_duration_ms(item.latency_ms),
                                    format::format_vnd(item.cost_vnd)
                                ));
                                ui.label("");
                                ui.end_row();
                            });
                            // --- Tokens/Cache (§7.2) ---
                            let pct = format::effective_cache_pct(&item);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(format::token_breakdown_text(&item)).size(12.0));
                                if let Some(p) = pct {
                                    if p >= 50.0 {
                                        ui.label(RichText::new("(cache cao)").size(11.0).color(Color32::from_rgb(0x0F, 0x76, 0x6E)));
                                    }
                                }
                            });
                            if !item.final_error_message.is_empty() {
                                egui::Frame::none()
                                    .fill(if dark { Color32::from_rgb(0x2A, 0x12, 0x15) } else { Color32::from_rgb(0xFE, 0xF2, 0xF2) })
                                    .rounding(egui::Rounding::same(6.0))
                                    .inner_margin(egui::Margin::same(8.0))
                                    .show(ui, |ui| {
                                        ui.label(RichText::new(item.final_error_message.as_str()).size(12.0));
                                    });
                                translate_row(
                                    ui,
                                    &translations_snapshot,
                                    &translate_provider,
                                    &item.final_error_message,
                                    &mut translate_req,
                                );
                            }
                            if let Some(rr) = &item.route_reason {
                                if !rr.is_empty() {
                                    ui.label(RichText::new(format!("Lý do chọn đường: {rr}")).size(11.0).color(ui.visuals().weak_text_color()));
                                }
                            }
                            ui.separator();
                            // --- Attempt-list (§6.3) ---
                            ui.label(RichText::new(format!("Các lần thử ({})", item.attempts.len())).strong());
                            if item.attempts.is_empty() {
                                if let Some(rr) = &item.route_reason {
                                    ui.label(RichText::new(rr.as_str()).size(11.0));
                                } else {
                                    ui.label("Không có attempt nào được ghi.");
                                }
                            }
                            let src = short_proto(item.src_proto.as_deref());
                            for a in &item.attempts {
                                egui::Frame::none()
                                    .fill(if dark { Color32::from_rgb(0x1E, 0x29, 0x3B) } else { Color32::from_rgb(0xF1, 0xF5, 0xF9) })
                                    .rounding(egui::Rounding::same(6.0))
                                    .inner_margin(egui::Margin::same(8.0))
                                    .show(ui, |ui| {
                                        let is_gate = a.attempt_kind.as_deref() == Some("gate_blocked");
                                        let st = a.status_code.unwrap_or(0);
                                        let result_txt = if is_gate {
                                            "Cổng chặn".to_string()
                                        } else if st >= 400 {
                                            format!("Lỗi HTTP {st}")
                                        } else if st > 0 {
                                            format!("HTTP {st}")
                                        } else {
                                            "—".to_string()
                                        };
                                        ui.label(RichText::new(format!(
                                            "#{} {} · {} · {}",
                                            a.attempt_no,
                                            a.leg_id,
                                            a.provider_id.clone().unwrap_or_else(|| "—".into()),
                                            a.model_id.clone().unwrap_or_else(|| "—".into())
                                        )).size(12.0).strong());
                                        ui.label(RichText::new(format!(
                                            "{}→{} · key {} · {} · {}{}",
                                            if src.is_empty() { "—".to_string() } else { src.clone() },
                                            short_proto(a.dst_proto.as_deref()),
                                            a.key_masked.clone().unwrap_or_else(|| "—".into()),
                                            result_txt,
                                            a.latency_ms.map(format::format_duration_ms).unwrap_or_else(|| "—".into()),
                                            a.script_action.as_ref().map(|s| format!(" · {s}")).unwrap_or_default()
                                        )).size(11.0).color(ui.visuals().weak_text_color()));
                                        if let Some(gr) = &a.gate_reason {
                                            if !gr.is_empty() {
                                                ui.label(RichText::new(format!("Cổng: {gr}")).size(11.0));
                                            }
                                        }
                                        if let Some(em) = &a.error_message {
                                            if !em.is_empty() {
                                                ui.label(RichText::new(em.as_str()).size(11.0).color(if dark { Color32::from_rgb(0xF8, 0x71, 0x71) } else { Color32::from_rgb(0xB9, 0x1C, 0x1C) }));
                                                translate_row(
                                                    ui,
                                                    &translations_snapshot,
                                                    &translate_provider,
                                                    em,
                                                    &mut translate_req,
                                                );
                                            }
                                        }
                                        if let Some(ec) = &a.error_class {
                                            if !ec.is_empty() {
                                                ui.label(RichText::new(format!("Lớp lỗi: {ec}")).size(11.0).color(ui.visuals().weak_text_color()));
                                            }
                                        }
                                        ui.horizontal(|ui| {
                                            if ui.small_button("Lọc theo leg này").clicked() {
                                                filter_leg = Some(a.leg_id.clone());
                                            }
                                            if ui.small_button("Mở leg trong Web UI").clicked() {
                                                open_webui = true;
                                            }
                                        });
                                    });
                                ui.add_space(4.0);
                            }
                            if !item.attempts.is_empty() {
                                ui.label(RichText::new("(Mở leg trong Web UI: mở trang chủ Web UI — tự chọn leg trong Studio, Web UI chưa có deep-link tới leg)").size(11.0).color(ui.visuals().weak_text_color()));
                            }
                            ui.separator();
                            // --- Wire 4 chặng (§6.4) ---
                            ui.label(RichText::new("Kiểm tra Wire 4 chặng (Zero-Content)").strong());
                            if panel.diag_loading && panel.diag.is_none() {
                                ui.label("Đang tải chẩn đoán…");
                            } else if panel.diag_failed || panel.diag.is_none() {
                                ui.label("Chưa có bản ghi Wire Trace");
                            } else {
                                let diag = panel.diag.as_ref().unwrap();
                                match wire::extract_wire(diag) {
                                    None => {
                                        ui.label("Chưa có bản ghi Wire Trace");
                                    }
                                    Some(w) => {
                                        ui.horizontal_wrapped(|ui| {
                                            if !w.mode_label.is_empty() {
                                                badge_ui(ui, &w.mode_label, BadgeVariant::Info, "");
                                            }
                                            if let Some(es) = &w.error_stage_label {
                                                badge_ui(ui, es, BadgeVariant::Error, "");
                                            }
                                            let lbl = w.summary_label();
                                            badge_ui(ui, &lbl, if w.is_clean() { BadgeVariant::Success } else { BadgeVariant::Warning }, "");
                                        });
                                        for st in &w.stages {
                                            egui::Frame::none()
                                                .fill(if dark { Color32::from_rgb(0x1E, 0x29, 0x3B) } else { Color32::from_rgb(0xF8, 0xFA, 0xFC) })
                                                .rounding(egui::Rounding::same(6.0))
                                                .inner_margin(egui::Margin::same(8.0))
                                                .show(ui, |ui| {
                                                    ui.horizontal(|ui| {
                                                        ui.label(RichText::new(st.title.as_str()).strong().size(12.0));
                                                        if !st.protocol.is_empty() {
                                                            ui.label(RichText::new(st.protocol.as_str()).monospace().size(11.0));
                                                        }
                                                        match st.state {
                                                            wire::StageState::Skipped => badge_ui(ui, "Bỏ qua", BadgeVariant::Neutral, ""),
                                                            wire::StageState::Ok => badge_ui(ui, "Hợp lệ", BadgeVariant::Success, ""),
                                                            wire::StageState::Warning => badge_ui(ui, "Cảnh báo", BadgeVariant::Warning, ""),
                                                        }
                                                    });
                                                    if !st.meta.is_empty() {
                                                        ui.label(RichText::new(st.meta.as_str()).size(11.0).color(ui.visuals().weak_text_color()));
                                                    }
                                                    if !st.timeline.is_empty() {
                                                        ui.label(RichText::new(st.timeline.as_str()).size(11.0).color(ui.visuals().weak_text_color()));
                                                    }
                                                });
                                            ui.add_space(4.0);
                                        }
                                        for an in &w.anomalies {
                                            let stage = an.stage.clone().unwrap_or_default();
                                            let healed = if an.healed == Some(true) { " (Đã tự vá)" } else { "" };
                                            ui.label(RichText::new(format!("{stage}: {} — {detail}{healed}", an.code, detail = an.detail)).size(11.0));
                                        }
                                        let others = wire::other_events(diag);
                                        if !others.is_empty() {
                                            ui.collapsing(format!("Sự kiện chẩn đoán khác ({})", others.len()), |ui| {
                                                for ev in others {
                                                    ui.horizontal_wrapped(|ui| {
                                                        ui.label(RichText::new(ev.event_code.as_str()).monospace().size(11.0));
                                                        let msg = ev.message_redacted.clone().filter(|m| !m.is_empty()).or_else(|| ev.field.clone()).unwrap_or_default();
                                                        if !msg.is_empty() {
                                                            ui.label(RichText::new(msg).size(11.0));
                                                        }
                                                        let sev = ev.severity.clone().unwrap_or_default().to_uppercase();
                                                        let v = match sev.as_str() {
                                                            "ERROR" => BadgeVariant::Error,
                                                            "WARNING" => BadgeVariant::Warning,
                                                            _ => BadgeVariant::Neutral,
                                                        };
                                                        if !sev.is_empty() {
                                                            badge_ui(ui, &sev, v, "");
                                                        }
                                                    });
                                                }
                                            });
                                        }
                                    }
                                }
                            }
                            ui.separator();
                            // --- Tags (§6.5) ---
                            ui.label(RichText::new("Tags").strong());
                            ui.horizontal_wrapped(|ui| {
                                for t in &item.tags {
                                    let (bg, fg) = tag_chip_colors(&t.tag, dark);
                                    egui::Frame::none()
                                        .fill(bg)
                                        .rounding(egui::Rounding::same(6.0))
                                        .inner_margin(egui::Margin::symmetric(6.0, 2.0))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(RichText::new(t.tag.as_str()).size(11.0).color(fg));
                                                if ui.small_button("×").on_hover_text("Gỡ tag").clicked() {
                                                    tag_remove = Some(t.tag.clone());
                                                }
                                            });
                                        });
                                }
                                if item.tags.is_empty() {
                                    ui.label(RichText::new("(chưa có tag)").size(11.0).color(ui.visuals().weak_text_color()));
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.add(egui::TextEdit::singleline(&mut panel.tag_input).desired_width(160.0).hint_text("Tag mới (≤64 ký tự)"));
                                if ui.button("+ Tag").clicked() {
                                    match crate::api::validate_tag(&panel.tag_input) {
                                        Ok(t) => {
                                            tag_add = Some(t);
                                            panel.tag_input.clear();
                                            panel.tag_error = None;
                                        }
                                        Err(e) => panel.tag_error = Some(e),
                                    }
                                }
                            });
                            if !tags_snapshot.is_empty() {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new("Tag sẵn có:").size(11.0).color(ui.visuals().weak_text_color()));
                                    for t in &tags_snapshot {
                                        if !item.tags.iter().any(|x| x.tag == *t) && ui.small_button(t.as_str()).clicked() {
                                            tag_add = Some(t.clone());
                                        }
                                    }
                                });
                            }
                            if let Some(e) = &panel.tag_error {
                                ui.colored_label(Color32::from_rgb(0xDC, 0x26, 0x26), format!("Tag: {e}"));
                            }
                            ui.separator();
                            // --- Sao chép (§6.6) ---
                            ui.horizontal_wrapped(|ui| {
                                if ui.button("Sao chép lỗi đầy đủ").clicked() {
                                    copy_text = Some(full_error_text(&item));
                                }
                                if ui.button("Sao chép JSON chi tiết").clicked() {
                                    copy_text = Some(panel.raw_json.clone());
                                }
                            });
                        });
            });
        let shown_w = resp.response.rect.width();
        if (shown_w - self.cfg.detail_width).abs() > 1.0 {
            self.cfg.detail_width = shown_w;
            self.state_dirty = true;
        }
        if let Some(text) = copy_text {
            ctx.copy_text(text);
        }
        if open_webui {
            self.open_web_ui();
        }
        if let Some(text) = translate_req {
            self.start_translate(text);
        }
        if let Some(leg) = filter_leg {
            self.leg_id = leg;
            self.panel = None;
            self.restore_panel_id = String::new();
            self.apply_filter_change();
        } else if close {
            self.panel = None;
            self.restore_panel_id = String::new();
        }
        if let Some(t) = tag_add {
            if let Some(p) = &self.panel {
                let id = p.id.clone();
                self.tag_op(&id, &t, true);
            }
        }
        if let Some(t) = tag_remove {
            if let Some(p) = &self.panel {
                let id = p.id.clone();
                self.tag_op(&id, &t, false);
            }
        }
    }

    /// Toast trong cửa sổ (góc phải-dưới) cho final_error qua SSE (§9.1).
    /// LỆCH CÓ GHI: SPEC nhắm toast Windows gốc; viewport phụ chưa kiểm chứng
    /// được trong môi trường này nên V1 dùng chồng toast trong cửa sổ —
    /// click toast vẫn mở app + panel chi tiết của request đó.
    /// v0.1.13 — TOAST LÀ CỬA SỔ RIÊNG, không còn nằm trong cửa sổ
    /// chính. Chủ bắt lỗi tận gốc 2026-12-09 23:08: "toast nằm trong
    /// cửa sổ chương trình thì toast làm gì" — đúng: toast trong cửa sổ
    /// thì app đang ở tray/bị che là không thấy gì, mất hẳn ý nghĩa
    /// thông báo. Nay toast là một viewport phụ: không trang trí,
    /// always-on-top, không cướp focus (with_active(false)), neo góc
    /// phải dưới của màn hình chính, tự hết hạn sau 10 giây. Bấm vào
    /// thẻ = hiện cửa sổ chính (kể cả đang ở tray) + mở chi tiết; bấm
    /// × = chỉ tắt thẻ đó.
    fn render_toast_window(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        self.toasts
            .retain(|c| now.duration_since(c.created) < Duration::from_secs(10));
        // v0.1.18: viewport toast được show MỖI frame để tồn tại thường
        // trực; builder luôn visible=false (tạo ẩn ngay từ đầu) và việc
        // hiện/ẩn đi qua ViewportCommand::Visible. Bản cũ chỉ show khi
        // có toast → hết toast là eframe huỷ cửa sổ, toast kế tiếp tạo
        // cửa sổ mới và Windows vẽ một nhịp cửa sổ to giữa màn hình
        // trước khi nó thu về góc phải-dưới (chủ bắt lỗi 2026-12-11).
        // Lưu ý patch() của egui so visible với active: cả hai đều
        // false ở đây nên builder không sinh lệnh Visible nào chen vào.
        let vp_id = egui::ViewportId::from_hash_of("nh_toast_window");
        let w = 360.0f32;
        let h = (self.toasts.len().max(1) as f32 * 98.0 + 10.0).min(520.0);
        let monitor = ctx.input(|i| i.viewport().monitor_size);
        let pos = monitor.map(|m| {
            egui::pos2((m.x - w - 12.0).max(0.0), (m.y - h - 52.0).max(0.0))
        });
        let mut builder = egui::ViewportBuilder::default()
            .with_title("NH Logs — lỗi cuối")
            .with_decorations(false)
            .with_always_on_top()
            .with_resizable(false)
            .with_active(false)
            .with_visible(false)
            .with_inner_size([w, h]);
        if let Some(p) = pos {
            builder = builder.with_position(p);
        }
        let mut dismiss: Option<u64> = None;
        let mut dismiss_only = false;
        let mut open_id: Option<String> = None;
        {
            let toasts = &self.toasts;
            ctx.show_viewport_immediate(vp_id, builder, |vctx, _class| {
                egui::CentralPanel::default().show(vctx, |ui| {
                    ui.set_width(340.0);
                    for card in toasts {
                        let dark = ui.visuals().dark_mode;
                        let resp = egui::Frame::none()
                            .fill(if dark { Color32::from_rgb(0x2A, 0x12, 0x15) } else { Color32::from_rgb(0xFE, 0xF2, 0xF2) })
                            .stroke(egui::Stroke::new(1.0, Color32::from_rgb(0xDC, 0x26, 0x26)))
                            .rounding(egui::Rounding::same(8.0))
                            .inner_margin(egui::Margin::same(10.0))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Lỗi cuối mới").strong().size(12.0).color(Color32::from_rgb(0xDC, 0x26, 0x26)));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if ui.small_button("×").clicked() {
                                            dismiss = Some(card.id);
                                            dismiss_only = true;
                                        }
                                    });
                                });
                                ui.label(RichText::new(card.title.as_str()).size(12.0));
                                ui.label(RichText::new(card.body.as_str()).size(11.0).color(ui.visuals().weak_text_color()));
                                if card.request_id.is_some() {
                                    ui.label(RichText::new("Nhấn để mở chi tiết").size(11.0).color(ui.visuals().weak_text_color()));
                                }
                            })
                            .response
                            .interact(egui::Sense::click());
                        if resp.clicked() && !dismiss_only {
                            if let Some(rid) = &card.request_id {
                                open_id = Some(rid.clone());
                            }
                            dismiss = Some(card.id);
                        }
                        ui.add_space(6.0);
                    }
                });
            });
        }
        let want_visible = !self.toasts.is_empty();
        if want_visible {
            // Đặt vị trí/kích thước TRƯỚC lệnh hiện, cùng một đợt lệnh:
            // cửa sổ xuất hiện ngay tại góc phải-dưới với đúng cỡ,
            // không có nhịp nào ở giữa màn hình.
            if let Some(p) = pos {
                ctx.send_viewport_cmd_to(vp_id, egui::ViewportCommand::OuterPosition(p));
                ctx.send_viewport_cmd_to(vp_id, egui::ViewportCommand::InnerSize(egui::vec2(w, h)));
            }
            if !self.toast_visible {
                self.toast_visible = true;
                ctx.send_viewport_cmd_to(vp_id, egui::ViewportCommand::Visible(true));
                crate::log::line("toast window show");
            }
        } else if self.toast_visible {
            self.toast_visible = false;
            ctx.send_viewport_cmd_to(vp_id, egui::ViewportCommand::Visible(false));
            crate::log::line("toast window hide");
        }
        if let Some(id) = dismiss {
            self.toasts.retain(|c| c.id != id);
        }
        if let Some(rid) = open_id {
            // Hiện cửa sổ chính (kể cả đang thu ở tray) rồi mở chi tiết.
            crate::tray::show_main_window();
            if self.offscreen_start {
                self.offscreen_start = false;
                if !self.mini_mode {
                    self.restore_geometry_cmds(ctx);
                }
            }
            self.window_hidden = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            self.open_detail(&rid);
        }
    }

    fn render_settings(&mut self, ctx: &egui::Context) {
        if !self.show_settings {
            return;
        }
        let mut open = true;
        egui::Window::new("Cấu hình")
            .open(&mut open)
            .resizable(false)
            .show(ctx, |ui| {
                egui::Grid::new("cfg_grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Địa chỉ daemon");
                    ui.add(egui::TextEdit::singleline(&mut self.cfg.base_url).desired_width(260.0));
                    ui.end_row();
                    ui.label("Theme");
                    egui::ComboBox::from_id_salt("cfg_theme")
                        .selected_text(match self.cfg.theme.as_str() {
                            "light" => "Sáng",
                            "dark" => "Tối",
                            _ => "Tự động (theo Windows)",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.cfg.theme, "auto".to_string(), "Tự động (theo Windows)");
                            ui.selectable_value(&mut self.cfg.theme, "light".to_string(), "Sáng");
                            ui.selectable_value(&mut self.cfg.theme, "dark".to_string(), "Tối");
                        });
                    ui.end_row();
                    ui.label("Số dòng/trang");
                    egui::ComboBox::from_id_salt("cfg_page_size")
                        .selected_text(format!("{}", self.cfg.page_size))
                        .show_ui(ui, |ui| {
                            for ps in [25i64, 50, 100] {
                                ui.selectable_value(&mut self.cfg.page_size, ps, ps.to_string());
                            }
                        });
                    ui.end_row();
                    ui.label("Token GitHub (cập nhật)");
                    ui.add(egui::TextEdit::singleline(&mut self.cfg.github_token).desired_width(260.0).password(true));
                    ui.end_row();
                });
                ui.label(RichText::new("Token GitHub để nút Cập nhật tải bản mới từ repo private nh-logs. Tạo tại github.com → Settings → Developer settings → Fine-grained tokens: chỉ chọn repo nh-logs, quyền Contents: Read-only. Dán vào là tự lưu, không cần bấm Lưu.").size(11.0).color(ui.visuals().weak_text_color()));
                if self.cfg.github_token != self.saved_github_token {
                    self.saved_github_token = self.cfg.github_token.clone();
                    let _ = crate::config::save(&self.cfg);
                    crate::log::line("github token saved from settings");
                    if matches!(self.update_state, UpdateState::Failed(_)) {
                        self.update_state = UpdateState::Idle;
                    }
                }
                ui.separator();
                ui.label(RichText::new("Dịch thông báo lỗi").strong());
                egui::Grid::new("cfg_translate_grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Nhà cung cấp");
                    egui::ComboBox::from_id_salt("cfg_translate_provider")
                        .selected_text(match self.cfg.translate_provider.as_str() {
                            "bing" => "Bing Translator",
                            "ai" => "AI endpoint (tự cấu hình)",
                            _ => "Google Translate",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.cfg.translate_provider, "google".to_string(), "Google Translate");
                            ui.selectable_value(&mut self.cfg.translate_provider, "bing".to_string(), "Bing Translator");
                            ui.selectable_value(&mut self.cfg.translate_provider, "ai".to_string(), "AI endpoint (tự cấu hình)");
                        });
                    ui.end_row();
                    ui.label("AI endpoint URL");
                    ui.add(egui::TextEdit::singleline(&mut self.cfg.translate_ai_url).desired_width(260.0).hint_text("http://127.0.0.1:8000/v1/chat/completions"));
                    ui.end_row();
                    ui.label("AI API key");
                    ui.add(egui::TextEdit::singleline(&mut self.cfg.translate_ai_key).desired_width(260.0).password(true));
                    ui.end_row();
                    ui.label("AI model");
                    ui.add(egui::TextEdit::singleline(&mut self.cfg.translate_ai_model).desired_width(260.0).hint_text("tên model rẻ/nhanh"));
                    ui.end_row();
                    ui.label("AI giao thức");
                    egui::ComboBox::from_id_salt("cfg_translate_ai_protocol")
                        .selected_text(match self.cfg.translate_ai_protocol.as_str() {
                            "responses" => "Responses (/v1/responses)",
                            _ => "Chat Completions (/v1/chat/completions)",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.cfg.translate_ai_protocol, "chat".to_string(), "Chat Completions (/v1/chat/completions)");
                            ui.selectable_value(&mut self.cfg.translate_ai_protocol, "responses".to_string(), "Responses (/v1/responses)");
                        });
                    ui.end_row();
                });
                ui.label(RichText::new("Nút Dịch trong chi tiết request dùng nhà cung cấp này. AI endpoint là API tương thích OpenAI — Chat Completions hoặc Responses (ví dụ chính NH Router); chỉ điền khi chọn AI. Đổi là tự lưu.").size(11.0).color(ui.visuals().weak_text_color()));
                let translate_cfg_now = (
                    self.cfg.translate_provider.clone(),
                    self.cfg.translate_ai_url.clone(),
                    self.cfg.translate_ai_key.clone(),
                    self.cfg.translate_ai_model.clone(),
                    self.cfg.translate_ai_protocol.clone(),
                );
                if translate_cfg_now != self.saved_translate_cfg {
                    self.saved_translate_cfg = translate_cfg_now;
                    let _ = crate::config::save(&self.cfg);
                    crate::log::line("translate settings saved from settings");
                }
                ui.separator();
                ui.checkbox(&mut self.cfg.toast_on_final_error, "Toast khi có request lỗi cuối (final_error)");
                ui.checkbox(&mut self.cfg.start_in_tray, "Khởi động ẩn trong tray (chỉ Windows)");
                ui.label(RichText::new(format!(
                    "Phiên bản nh-logs v{} · File log chẩn đoán: {}",
                    env!("CARGO_PKG_VERSION"),
                    crate::log::log_path().display()
                )).size(11.0).color(ui.visuals().weak_text_color()));
                ui.horizontal(|ui| {
                    if ui.button("Lưu cấu hình").clicked() {
                        self.page_size = self.cfg.page_size;
                        let _ = crate::config::save(&self.cfg);
                        self.theme_applied = false; // áp lại theme ở frame sau
                        self.stop_sse();
                        if self.live_on {
                            self.start_sse();
                        }
                        self.apply_filter_change();
                    }
                    if ui.button("Đóng").clicked() {
                        self.show_settings = false;
                    }
                    ui.separator();
                    // Đường thoát độc lập với tray (kể cả khi tray hỏng):
                    // cùng quit path với menu "Thoát" của tray.
                    if ui.button("Thoát").clicked() {
                        self.quit_app(ctx);
                    }
                });
            });
        if !open {
            self.show_settings = false;
        }
    }
}

/// Hàng nút Dịch + bản dịch dưới một thông báo lỗi (v0.1.20).
/// Bấm nút mới dịch; bản dịch hiện dưới bản gốc, giữ nguyên bản gốc.
/// Tooltip bảng tự sơn bằng painter (v0.1.14, dùng chung Requests/Lượt):
/// đo galley bằng font thật, wrap tối đa 520px, lật phía khi chạm mép
/// màn hình. Không dùng show_tooltip_at_pointer: Area của egui nhớ kích
/// thước theo id và label wrap theo bề rộng nhớ đó, tạo vòng lặp tự
/// khoá khiến tooltip kẹt ở bề rộng hẹp sau một lần hover sát mép phải.
fn paint_table_tooltip(
    ui: &egui::Ui,
    tip: &str,
    pointer_pos: Option<egui::Pos2>,
    text_color: Color32,
) {
    if let Some(p) = pointer_pos {
        let screen = ui.ctx().screen_rect();
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::new("table-tip-layer"),
        ));
        let galley = painter.layout(
            tip.to_string(),
            egui::FontId::proportional(12.0),
            text_color,
            520.0,
        );
        let pad = egui::vec2(8.0, 6.0);
        let size = galley.size() + pad * 2.0;
        let mut origin = p + egui::vec2(14.0, 18.0);
        if origin.x + size.x > screen.max.x - 4.0 {
            origin.x = (p.x - size.x - 6.0).max(screen.min.x + 4.0);
        }
        if origin.y + size.y > screen.max.y - 4.0 {
            origin.y = (p.y - size.y - 8.0).max(screen.min.y + 4.0);
        }
        let rect = egui::Rect::from_min_size(origin, size);
        let visuals = ui.visuals();
        painter.rect_filled(rect, egui::Rounding::same(6.0), visuals.window_fill());
        painter.rect_stroke(rect, egui::Rounding::same(6.0), visuals.window_stroke());
        painter.galley(origin + pad, galley, text_color);
    }
}

fn translate_cache_key(provider: &str, text: &str) -> String {
    format!("{provider}\n{text}")
}

fn translate_row(
    ui: &mut egui::Ui,
    translations: &std::collections::HashMap<String, TranslationState>,
    provider: &str,
    text: &str,
    req: &mut Option<String>,
) {
    match translations.get(&translate_cache_key(provider, text)) {
        Some(TranslationState::Done(t)) => {
            ui.label(
                RichText::new(format!("Bản dịch: {t}"))
                    .size(11.5)
                    .color(if ui.visuals().dark_mode {
                        Color32::from_rgb(0x93, 0xC5, 0xFD)
                    } else {
                        Color32::from_rgb(0x1D, 0x4E, 0xD8)
                    }),
            );
        }
        Some(TranslationState::Pending) => {
            ui.label(
                RichText::new("Đang dịch…")
                    .size(11.0)
                    .color(ui.visuals().weak_text_color()),
            );
        }
        Some(TranslationState::Failed(e)) => {
            if ui.small_button("Dịch lại").clicked() {
                *req = Some(text.to_string());
            }
            ui.label(
                RichText::new(e.as_str())
                    .size(11.0)
                    .color(Color32::from_rgb(0xDC, 0x26, 0x26)),
            );
        }
        None => {
            if ui
                .small_button("Dịch")
                .on_hover_text("Dịch thông báo lỗi này sang tiếng Việt (nhà cung cấp chọn trong Cấu hình)")
                .clicked()
            {
                *req = Some(text.to_string());
            }
        }
    }
}
