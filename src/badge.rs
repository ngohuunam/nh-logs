//! Badge Nguồn lỗi + nhãn loại request + parse đường đi —
//! port nguyên văn `formatErrorStageBadge`, `chainLabelForType`,
//! `chainVariantForType` (format-vi.ts) và `parseHops` (screen-logs.ts),
//! đối chiếu bảng ưu tiên SPEC §7.1.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadgeVariant {
    Error,
    Warning,
    Neutral,
    Info,
    Success,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ErrorStageBadge {
    pub label: String,
    pub variant: BadgeVariant,
    pub title: String,
}

/// Port 1-1 formatErrorStageBadge: kiểm theo ĐÚNG thứ tự ưu tiên của bản gốc.
/// `msg_or`: nếu final_error_message rỗng thì dùng câu mặc định.
#[allow(clippy::too_many_arguments)]
pub fn error_stage_badge(
    outcome_category: &str,
    status_code: i64,
    final_error_class: Option<&str>,
    final_error_message: &str,
) -> Option<ErrorStageBadge> {
    let oc = outcome_category.trim();
    let st = status_code;
    let ec = final_error_class.unwrap_or("").trim();
    let msg = final_error_message.trim();
    let b = |label: &str, variant: BadgeVariant, default_title: &str| -> Option<ErrorStageBadge> {
        Some(ErrorStageBadge {
            label: label.to_string(),
            variant,
            title: if msg.is_empty() { default_title.to_string() } else { msg.to_string() },
        })
    };
    if oc == "gate_blocked_all" {
        return b("AND-Gate chặn", BadgeVariant::Warning, "Yêu cầu bị cổng năng lực (AND-Gate) của Leg chặn");
    }
    if oc == "unassigned_type" {
        return b("Chưa gán dây", BadgeVariant::Warning, "Client chưa được gán Template cho loại request này");
    }
    if oc == "client_disabled" {
        return b("Client tắt", BadgeVariant::Neutral, "Client đang bị vô hiệu hóa");
    }
    if oc == "client_4xx" {
        return b("Client 4xx", BadgeVariant::Warning, "Payload hoặc tham số từ Client không hợp lệ");
    }
    if ec == "client_disconnected" || st == 499 {
        return b("Client ngắt (499)", BadgeVariant::Neutral, "Client đóng kết nối trước khi nhận xong phản hồi");
    }
    if ec == "ssrf_blocked" {
        return b("SSRF chặn", BadgeVariant::Error, "URL upstream bị chặn bởi kiểm tra an toàn SSRF");
    }
    if ec == "timeout" || st == 504 {
        return b("Upstream Timeout", BadgeVariant::Error, "Upstream quá hạn chờ phản hồi");
    }
    if ec == "stream_error" {
        return b("Đứt luồng SSE", BadgeVariant::Error, "Luồng SSE upstream bị gián đoạn hoặc lỗi giữa chừng");
    }
    if ec == "429" || st == 429 {
        return b("Upstream 429", BadgeVariant::Warning, "Upstream giới hạn tốc độ / hết quota (429)");
    }
    if oc == "recovered" {
        // bản gốc: title cố định, không lấy msg
        return Some(ErrorStageBadge {
            label: "Đã cứu".to_string(),
            variant: BadgeVariant::Warning,
            title: "Phải chuyển hướng sang Leg/Key dự phòng mới thành công".to_string(),
        });
    }
    if oc == "final_error" || st >= 400 {
        let label = if st >= 500 {
            format!("Upstream {st}")
        } else if st >= 400 {
            format!("Upstream {st}")
        } else {
            "Lỗi upstream".to_string()
        };
        return Some(ErrorStageBadge {
            title: if msg.is_empty() { label.clone() } else { msg.to_string() },
            label,
            variant: BadgeVariant::Error,
        });
    }
    None
}

/// Port 1-1 `formatTurnErrorStageBadge` (format-vi.ts) — badge lỗi cấp lượt,
/// SPEC §7.3. Thứ tự ưu tiên: timeout → stream_error → ssrf_blocked → 429 →
/// gate (n) → chưa gán dây → client tắt → client 4xx → client ngắt →
/// 5xx → 4xx → lỗi upstream (turn_status=error) → đã cứu (n).
pub fn turn_error_stage_badge(turn: &crate::models::LogTurnItem) -> Option<ErrorStageBadge> {
    let has = |c: &str| turn.error_classes.iter().any(|x| x.trim() == c);
    let b = |label: String, variant: BadgeVariant, title: String| {
        Some(ErrorStageBadge { label, variant, title })
    };
    if has("timeout") {
        return b("Upstream Timeout".into(), BadgeVariant::Error, "Trong lượt có request bị Upstream Timeout".into());
    }
    if has("stream_error") {
        return b("Đứt luồng SSE".into(), BadgeVariant::Error, "Trong lượt có request đứt luồng SSE".into());
    }
    if has("ssrf_blocked") {
        return b("SSRF chặn".into(), BadgeVariant::Error, "Trong lượt có request bị SSRF guard chặn".into());
    }
    if has("429") {
        return b("Upstream 429".into(), BadgeVariant::Warning, "Trong lượt có request gặp Upstream 429 / Quota".into());
    }
    if turn.gate_blocked_count.unwrap_or(0) > 0 {
        let n = turn.gate_blocked_count.unwrap_or(0);
        return b(format!("AND-Gate chặn ({n})"), BadgeVariant::Warning, format!("{n} request bị cổng năng lực (AND-Gate) chặn"));
    }
    if turn.unassigned_count.unwrap_or(0) > 0 {
        let n = turn.unassigned_count.unwrap_or(0);
        return b("Chưa gán dây".into(), BadgeVariant::Warning, format!("{n} request chưa gán Template"));
    }
    if turn.client_disabled_count.unwrap_or(0) > 0 {
        return b("Client tắt".into(), BadgeVariant::Neutral, "Client đang tắt khi gửi request trong lượt".into());
    }
    if turn.client_4xx_count.unwrap_or(0) > 0 {
        let n = turn.client_4xx_count.unwrap_or(0);
        return b("Client 4xx".into(), BadgeVariant::Warning, format!("{n} request gửi sai từ Client (4xx)"));
    }
    if turn.disconnected_count.unwrap_or(0) > 0 {
        let n = turn.disconnected_count.unwrap_or(0);
        return b("Client ngắt (499)".into(), BadgeVariant::Neutral, format!("{n} request Client tự ngắt (499)"));
    }
    if has("5xx") {
        return b("Upstream 5xx".into(), BadgeVariant::Error, "Trong lượt có request lỗi Upstream 5xx".into());
    }
    if has("4xx") {
        return b("Upstream 4xx".into(), BadgeVariant::Error, "Trong lượt có request lỗi Upstream 4xx".into());
    }
    if turn.turn_status == "error" {
        return b("Lỗi upstream".into(), BadgeVariant::Error, "Trong lượt có request bị lỗi".into());
    }
    if turn.recovered_count > 0 {
        let n = turn.recovered_count;
        return b(format!("Đã cứu ({n})"), BadgeVariant::Warning, format!("{n} request đã failover thành công"));
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChainVariant {
    Text,
    Vision,
    Image,
    Video,
}

pub fn chain_variant(request_type: &str) -> ChainVariant {
    match request_type.to_uppercase().as_str() {
        "VISION" => ChainVariant::Vision,
        "IMAGE" => ChainVariant::Image,
        "VIDEO" => ChainVariant::Video,
        _ => ChainVariant::Text,
    }
}

pub fn chain_label(request_type: &str) -> &'static str {
    match request_type.to_uppercase().as_str() {
        "VISION" => "VISION",
        "IMAGE" => "SINH ẢNH",
        "VIDEO" => "SINH VIDEO",
        _ => "TEXT + TOOL",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HopStatus {
    Ok,
    Error,
    GateBlocked,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PathHop {
    pub leg_id: String,
    pub status: HopStatus,
}

/// Port parseHops của screen-logs.ts: tách bằng "->" (bản gốc tách "->" rồi trim,
/// chuỗi thật của backend ngăn cách bằng " -> "), hop chứa "(gate)" là gate-blocked,
/// còn lại: final_error hoặc không phải hop cuối -> error, hop cuối -> ok.
/// Hàm này KHÔNG rút gọn >3 leg (rút gọn là việc của tầng hiển thị, như nh-path-cell).
pub fn parse_hops(summary: &str, final_error: bool) -> Vec<PathHop> {
    let parts: Vec<&str> = summary.split("->").map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
    let len = parts.len();
    parts
        .into_iter()
        .enumerate()
        .map(|(idx, leg_id)| PathHop {
            leg_id: leg_id.to_string(),
            status: if leg_id.contains("(gate)") {
                HopStatus::GateBlocked
            } else if final_error || idx < len - 1 {
                HopStatus::Error
            } else {
                HopStatus::Ok
            },
        })
        .collect()
}

/// Dựng chuỗi hiển thị path-cell giống nh-path-cell: tối đa [đầu, … (+n), cuối]
/// khi > 3 hop; nối bằng " → ".
pub fn path_display(hops: &[PathHop]) -> String {
    if hops.is_empty() {
        return "—".to_string();
    }
    if hops.len() <= 3 {
        return hops.iter().map(|h| h.leg_id.as_str()).collect::<Vec<_>>().join(" → ");
    }
    format!(
        "{} → … (+{}) → {}",
        hops[0].leg_id,
        hops.len() - 2,
        hops[hops.len() - 1].leg_id
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn badge(oc: &str, st: i64, ec: Option<&str>) -> Option<ErrorStageBadge> {
        error_stage_badge(oc, st, ec, "")
    }

    // --- 11 trường hợp SPEC §7.1, theo thứ tự ưu tiên ---
    #[test]
    fn case01_gate_blocked() {
        let b = badge("gate_blocked_all", 0, None).unwrap();
        assert_eq!(b.label, "AND-Gate chặn");
        assert_eq!(b.variant, BadgeVariant::Warning);
    }
    #[test]
    fn case02_unassigned() {
        let b = badge("unassigned_type", 422, None).unwrap();
        assert_eq!(b.label, "Chưa gán dây");
        assert_eq!(b.variant, BadgeVariant::Warning);
    }
    #[test]
    fn case03_client_disabled() {
        let b = badge("client_disabled", 403, None).unwrap();
        assert_eq!(b.label, "Client tắt");
        assert_eq!(b.variant, BadgeVariant::Neutral);
    }
    #[test]
    fn case04_client_4xx() {
        let b = badge("client_4xx", 400, None).unwrap();
        assert_eq!(b.label, "Client 4xx");
        assert_eq!(b.variant, BadgeVariant::Warning);
    }
    #[test]
    fn case05_client_disconnected() {
        let b = badge("", 200, Some("client_disconnected")).unwrap();
        assert_eq!(b.label, "Client ngắt (499)");
        let b2 = badge("", 499, None).unwrap();
        assert_eq!(b2.label, "Client ngắt (499)");
        assert_eq!(b2.variant, BadgeVariant::Neutral);
    }
    #[test]
    fn case06_ssrf() {
        let b = badge("final_error", 502, Some("ssrf_blocked")).unwrap();
        assert_eq!(b.label, "SSRF chặn");
        assert_eq!(b.variant, BadgeVariant::Error);
    }
    #[test]
    fn case07_timeout() {
        let b = badge("final_error", 502, Some("timeout")).unwrap();
        assert_eq!(b.label, "Upstream Timeout");
        let b2 = badge("", 504, None).unwrap();
        assert_eq!(b2.label, "Upstream Timeout");
    }
    #[test]
    fn case08_stream_error() {
        let b = badge("final_error", 502, Some("stream_error")).unwrap();
        assert_eq!(b.label, "Đứt luồng SSE");
        assert_eq!(b.variant, BadgeVariant::Error);
    }
    #[test]
    fn case09_429() {
        let b = badge("final_error", 502, Some("429")).unwrap();
        assert_eq!(b.label, "Upstream 429");
        let b2 = badge("", 429, None).unwrap();
        assert_eq!(b2.label, "Upstream 429");
        assert_eq!(b2.variant, BadgeVariant::Warning);
    }
    #[test]
    fn case10_recovered() {
        let b = badge("recovered", 200, None).unwrap();
        assert_eq!(b.label, "Đã cứu");
        assert_eq!(b.variant, BadgeVariant::Warning);
    }
    #[test]
    fn case11_final_error_and_none() {
        let b = badge("final_error", 502, Some("5xx")).unwrap();
        assert_eq!(b.label, "Upstream 502");
        assert_eq!(b.variant, BadgeVariant::Error);
        let b2 = badge("final_error", 0, None).unwrap();
        assert_eq!(b2.label, "Lỗi upstream");
        // request ok thường -> không badge
        assert!(badge("ok", 200, None).is_none());
        assert!(badge("", 200, None).is_none());
    }

    #[test]
    fn priority_gate_beats_timeout() {
        // gate_blocked_all đứng đầu bảng: thắng cả timeout/504
        let b = badge("gate_blocked_all", 504, Some("timeout")).unwrap();
        assert_eq!(b.label, "AND-Gate chặn");
    }

    #[test]
    fn title_uses_message_when_present() {
        let b = error_stage_badge("final_error", 502, Some("timeout"), "upstream chậm 30s").unwrap();
        assert_eq!(b.title, "upstream chậm 30s");
    }

    // --- parseHops ---
    #[test]
    fn hops_straight() {
        let h = parse_hops("A-1", false);
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].status, HopStatus::Ok);
    }
    #[test]
    fn hops_failover() {
        let h = parse_hops("A-1 -> B-1", false);
        assert_eq!(h.len(), 2);
        assert_eq!(h[0].status, HopStatus::Error);
        assert_eq!(h[1].status, HopStatus::Ok);
        assert_eq!(path_display(&h), "A-1 → B-1");
    }
    #[test]
    fn hops_final_error_all_error() {
        let h = parse_hops("A-1 -> B-1", true);
        assert!(h.iter().all(|x| x.status == HopStatus::Error));
    }
    #[test]
    fn hops_gate() {
        let h = parse_hops("A-2 (gate) -> B-1", false);
        assert_eq!(h[0].status, HopStatus::GateBlocked);
        assert_eq!(h[1].status, HopStatus::Ok);
    }
    #[test]
    fn hops_many_not_truncated_at_parse() {
        let h = parse_hops("A-1 -> B-1 -> C-1 -> D-1 -> E-1", false);
        assert_eq!(h.len(), 5); // parse giữ nguyên 5
        // chỉ tầng hiển thị mới rút gọn
        assert_eq!(path_display(&h), "A-1 → … (+3) → E-1");
    }
    #[test]
    fn hops_empty() {
        assert!(parse_hops("", false).is_empty());
        assert_eq!(path_display(&[]), "—");
    }

    // --- badge cấp lượt (SPEC §7.3) ---
    fn turn(classes: &[&str]) -> crate::models::LogTurnItem {
        crate::models::LogTurnItem {
            error_classes: classes.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn turn_badge_priority_timeout_first() {
        let mut t = turn(&["5xx", "timeout"]);
        t.gate_blocked_count = Some(3);
        let b = turn_error_stage_badge(&t).unwrap();
        assert_eq!(b.label, "Upstream Timeout");
        assert_eq!(b.variant, BadgeVariant::Error);
    }
    #[test]
    fn turn_badge_gate_count() {
        let mut t = turn(&[]);
        t.gate_blocked_count = Some(2);
        t.recovered_count = 5;
        let b = turn_error_stage_badge(&t).unwrap();
        assert_eq!(b.label, "AND-Gate chặn (2)");
    }
    #[test]
    fn turn_badge_recovered_last() {
        let mut t = turn(&[]);
        t.recovered_count = 3;
        let b = turn_error_stage_badge(&t).unwrap();
        assert_eq!(b.label, "Đã cứu (3)");
        assert_eq!(b.variant, BadgeVariant::Warning);
    }
    #[test]
    fn turn_badge_error_status_and_none() {
        let mut t = turn(&[]);
        t.turn_status = "error".into();
        assert_eq!(turn_error_stage_badge(&t).unwrap().label, "Lỗi upstream");
        let ok = turn(&[]);
        assert!(turn_error_stage_badge(&ok).is_none());
    }
    #[test]
    fn turn_badge_5xx_beats_generic_error() {
        let mut t = turn(&["5xx"]);
        t.turn_status = "error".into();
        assert_eq!(turn_error_stage_badge(&t).unwrap().label, "Upstream 5xx");
    }

    #[test]
    fn chain_labels() {
        assert_eq!(chain_label("TEXT_TOOL"), "TEXT + TOOL");
        assert_eq!(chain_label("VISION"), "VISION");
        assert_eq!(chain_label("image"), "SINH ẢNH");
        assert_eq!(chain_label("VIDEO"), "SINH VIDEO");
        assert_eq!(chain_variant("VISION"), ChainVariant::Vision);
        assert_eq!(chain_variant("whatever"), ChainVariant::Text);
    }
}
