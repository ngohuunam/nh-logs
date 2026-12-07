//! Format số/giờ tiếng Việt — port từ `ui/src/lib/format-vi.ts`.
//!
//! TODO(M1-spike): múi giờ cố định UTC+7 (Asia/Saigon). Bản chính thức nên đọc
//! múi giờ hệ điều hành thay vì hard-code.

/// Lệch múi giờ cố định cho spike: UTC+7, tính bằng giây.
pub const UTC_OFFSET_SECS: i64 = 7 * 3600;

/// Chèn dấu chấm phân cách nghìn kiểu vi-VN: 12483 -> "12.483", -1234 -> "-1.234".
pub fn format_number(n: i64) -> String {
    let neg = n < 0;
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(c);
    }
    if neg {
        format!("-{out}")
    } else {
        out
    }
}

/// formatVnd của format-vi.ts: làm tròn, phân cách chấm, hậu tố "đ".
pub fn format_vnd(v: f64) -> String {
    if !v.is_finite() {
        return "0đ".to_string();
    }
    format!("{}đ", format_number(v.round() as i64))
}

/// Số thập phân tối đa 1 chữ số kiểu vi-VN (dấu phẩy): 1.5 -> "1,5", 2.0 -> "2".
fn fmt_decimal_1(v: f64) -> String {
    let r = (v * 10.0).round() / 10.0;
    if (r.fract()).abs() < f64::EPSILON {
        format_number(r as i64)
    } else {
        let int_part = r.trunc() as i64;
        let frac = ((r - r.trunc()).abs() * 10.0).round() as i64;
        format!("{},{}", format_number(int_part), frac)
    }
}

/// formatTokens: 0 -> "0", 999 -> "999", 48200 -> "48,2k", 1_500_000 -> "1,5M".
pub fn format_tokens(n: i64) -> String {
    if n <= 0 {
        return "0".to_string();
    }
    if n >= 1_000_000 {
        format!("{}M", fmt_decimal_1(n as f64 / 1_000_000.0))
    } else if n >= 1_000 {
        format!("{}k", fmt_decimal_1(n as f64 / 1_000.0))
    } else {
        format_number(n)
    }
}

/// formatPct với số chữ số thập phân cho trước; None -> "—".
pub fn format_pct(value: Option<f64>, digits: usize) -> String {
    match value {
        Some(v) if v.is_finite() => {
            let p = 10f64.powi(digits as i32);
            let r = (v * p).round() / p;
            if digits == 0 {
                format!("{}%", format_number(r as i64))
            } else {
                let int_part = r.trunc() as i64;
                let frac = ((r - r.trunc()).abs() * p).round() as i64;
                format!("{},{:0width$}%", format_number(int_part), frac, width = digits)
            }
        }
        _ => "—".to_string(),
    }
}

/// calcCachePct của format-vi.ts — NGUYÊN VĂN code gốc:
/// `cached / input` (cached bị kẹp tối đa = input), input <= 0 -> None.
///
/// LƯU Ý CHÊNH LỆCH: SPEC §7.2 / UI-SPEC §14 ghi "cache ÷ (vào + cache)",
/// nhưng code Web UI đang chạy tính `cached / input`. Hàm này bám code đang chạy
/// (đúng nguyên tắc "code thắng tài liệu" của SPEC) — đã ghi vào M1-REPORT.
pub fn calc_cache_pct(input_tokens: i64, cached_tokens: i64) -> Option<f64> {
    let inp = input_tokens.max(0);
    if inp <= 0 {
        return None;
    }
    let cached = cached_tokens.max(0).min(inp);
    Some(((cached as f64 * 100.0) / inp as f64).round())
}

/// Cache % hiệu dụng của 1 item: ưu tiên trường `cache_pct` server trả,
/// thiếu thì tính lại bằng calc_cache_pct.
pub fn effective_cache_pct(item: &crate::models::LogRequestItem) -> Option<f64> {
    match item.cache_pct {
        Some(v) if v.is_finite() => Some(v),
        _ => calc_cache_pct(item.input_tokens, item.cached_tokens),
    }
}

/// Chuỗi "In x | Out y | Cache z | p%" dùng cho cột Tokens/Cache.
pub fn token_breakdown_text(item: &crate::models::LogRequestItem) -> String {
    let pct = effective_cache_pct(item);
    let pct_text = match pct {
        Some(p) => format_pct(Some(p), if p.fract() == 0.0 { 0 } else { 1 }),
        None => "0%".to_string(),
    };
    format!(
        "In {} | Out {} | Cache {} | {}",
        format_tokens(item.input_tokens),
        format_tokens(item.output_tokens),
        format_tokens(item.cached_tokens),
        pct_text
    )
}

/// Guard của formatTime: > 1e12 coi là mili-giây, còn lại là giây. 0 -> None.
fn to_epoch_seconds(ts: f64) -> Option<i64> {
    if ts == 0.0 || !ts.is_finite() {
        return None;
    }
    if ts > 1e12 {
        Some((ts / 1000.0) as i64)
    } else {
        Some(ts as i64)
    }
}

/// Đổi epoch giây (UTC) sang (năm, tháng, ngày, giờ, phút, giây) tại UTC+7.
/// Thuật toán civil-from-days của Howard Hinnant, không cần crate ngoài.
fn civil_from_epoch(epoch_secs_utc: i64) -> (i64, u32, u32, u32, u32, u32) {
    let local = epoch_secs_utc + UTC_OFFSET_SECS;
    let days = local.div_euclid(86_400);
    let secs = local.rem_euclid(86_400);
    let (h, m, s) = ((secs / 3600) as u32, ((secs % 3600) / 60) as u32, (secs % 60) as u32);
    // civil_from_days
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let yr = if mo <= 2 { y + 1 } else { y };
    (yr, mo, d, h, m, s)
}

/// (HH:MM:SS, DD/MM/YYYY) cho ô Thời gian 2 dòng; ts = 0 -> ("—", "—").
pub fn format_time_parts(ts: f64) -> (String, String) {
    match to_epoch_seconds(ts) {
        None => ("—".to_string(), "—".to_string()),
        Some(ep) => {
            let (y, mo, d, h, mi, s) = civil_from_epoch(ep);
            (
                format!("{h:02}:{mi:02}:{s:02}"),
                format!("{d:02}/{mo:02}/{y}"),
            )
        }
    }
}

/// Thời gian 1 dòng kiểu Web UI hiện tại (daemon v0.7.x): "07-12 20:37:01"
/// (DD-MM HH:MM:SS). ts = 0 -> "—".
pub fn format_time_line(ts: f64) -> String {
    match to_epoch_seconds(ts) {
        None => "—".to_string(),
        Some(ep) => {
            let (_y, mo, d, h, mi, s) = civil_from_epoch(ep);
            format!("{d:02}-{mo:02} {h:02}:{mi:02}:{s:02}")
        }
    }
}

/// Độ trễ humanize kiểu Web UI hiện tại (đối chiếu cặp số thật từ ảnh chụp
/// daemon v0.7.13 ngày 2026-12-07 — cùng 1 request, app cũ in ms thô, Web in):
/// 29.974 -> "30s", 34.464 -> "34,5s", 10.967 -> "11s", 44.675 -> "44,7s",
/// 129.575 -> "2,2m", ~61 -> "1m". Quy tắc suy ra: đổi sang đơn vị lớn nhất
/// phù hợp (ms -> s -> m -> h), làm tròn 1 chữ số thập phân, bỏ ",0" khi tròn.
/// Dưới 1 giây giữ nguyên ms ("850 ms"). Không hợp lệ/âm -> "—".
pub fn format_duration_ms(ms: f64) -> String {
    if !ms.is_finite() || ms < 0.0 {
        return "—".to_string();
    }
    if ms < 1000.0 {
        format!("{} ms", format_number(ms.round() as i64))
    } else if ms < 60_000.0 {
        format!("{}s", fmt_decimal_1(ms / 1000.0))
    } else if ms < 3_600_000.0 {
        format!("{}m", fmt_decimal_1(ms / 60_000.0))
    } else {
        format!("{}h", fmt_decimal_1(ms / 3_600_000.0))
    }
}

/// truncateMiddle của format-vi.ts: quá max_len ký tự -> giữ head + "…" + tail.
pub fn truncate_middle(text: &str, max_len: usize, head: usize, tail: usize) -> String {
    let s = text.trim();
    if s.is_empty() {
        return "—".to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max_len {
        return s.to_string();
    }
    let head_s: String = chars.iter().take(head).collect();
    let tail_s: String = chars.iter().skip(chars.len().saturating_sub(tail)).collect();
    format!("{head_s}…{tail_s}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_dot_thousands() {
        assert_eq!(format_number(0), "0");
        assert_eq!(format_number(999), "999");
        assert_eq!(format_number(12_483), "12.483");
        assert_eq!(format_number(412_600), "412.600");
        assert_eq!(format_number(1_234_567), "1.234.567");
        assert_eq!(format_number(-1_234), "-1.234");
    }

    #[test]
    fn vnd_format() {
        assert_eq!(format_vnd(0.0), "0đ");
        assert_eq!(format_vnd(412_600.0), "412.600đ");
        assert_eq!(format_vnd(1_500.4), "1.500đ");
        assert_eq!(format_vnd(f64::NAN), "0đ");
    }

    #[test]
    fn tokens_short() {
        assert_eq!(format_tokens(0), "0");
        assert_eq!(format_tokens(-5), "0");
        assert_eq!(format_tokens(999), "999");
        assert_eq!(format_tokens(48_200), "48,2k");
        assert_eq!(format_tokens(1_000), "1k");
        assert_eq!(format_tokens(1_500_000), "1,5M");
    }

    #[test]
    fn cache_pct_edges() {
        // mẫu số 0 -> None (hiện "—")
        assert_eq!(calc_cache_pct(0, 0), None);
        assert_eq!(calc_cache_pct(0, 100), None);
        assert_eq!(calc_cache_pct(-10, 5), None);
        // bình thường: cached/input theo code gốc
        assert_eq!(calc_cache_pct(100, 50), Some(50.0));
        assert_eq!(calc_cache_pct(100, 0), Some(0.0));
        assert_eq!(calc_cache_pct(3, 1), Some(33.0));
        // cached > input bị kẹp về 100%
        assert_eq!(calc_cache_pct(100, 250), Some(100.0));
    }

    #[test]
    fn time_parts_utc7() {
        // 2026-12-07T00:00:00Z = 1796860800? tính trực tiếp: dùng mốc đã biết
        // 2025-01-01T00:00:00Z = 1735689600 -> giờ VN 07:00:00 ngày 01/01/2025
        let (t, d) = format_time_parts(1_735_689_600.0);
        assert_eq!(t, "07:00:00");
        assert_eq!(d, "01/01/2025");
        // mili-giây guard: cùng mốc nhưng *1000
        let (t2, d2) = format_time_parts(1_735_689_600_000.0);
        assert_eq!((t2.as_str(), d2.as_str()), ("07:00:00", "01/01/2025"));
        // 0 -> gạch
        assert_eq!(format_time_parts(0.0), ("—".into(), "—".into()));
    }

    #[test]
    fn time_line_one_line() {
        // 2025-01-01T00:00:00Z -> giờ VN 07:00:00 ngày 01-01
        assert_eq!(format_time_line(1_735_689_600.0), "01-01 07:00:00");
        assert_eq!(format_time_line(0.0), "—");
    }

    #[test]
    fn duration_humanized_web_pairs() {
        // Cặp số thật đối chiếu Web UI daemon v0.7.13 (ảnh chụp 2026-12-07).
        assert_eq!(format_duration_ms(29_974.0), "30s");
        assert_eq!(format_duration_ms(34_464.0), "34,5s");
        assert_eq!(format_duration_ms(25_159.0), "25,2s");
        assert_eq!(format_duration_ms(10_967.0), "11s");
        assert_eq!(format_duration_ms(22_021.0), "22s");
        assert_eq!(format_duration_ms(44_675.0), "44,7s");
        assert_eq!(format_duration_ms(34_059.0), "34,1s");
        assert_eq!(format_duration_ms(18_464.0), "18,5s");
        assert_eq!(format_duration_ms(24_359.0), "24,4s");
        assert_eq!(format_duration_ms(25_655.0), "25,7s");
        assert_eq!(format_duration_ms(129_575.0), "2,2m");
        assert_eq!(format_duration_ms(102_000.0), "1,7m");
        assert_eq!(format_duration_ms(61_000.0), "1m");
        // dưới 1 giây giữ ms; biên đơn vị; giờ; giá trị hỏng
        assert_eq!(format_duration_ms(850.0), "850 ms");
        assert_eq!(format_duration_ms(999.0), "999 ms");
        assert_eq!(format_duration_ms(1000.0), "1s");
        assert_eq!(format_duration_ms(59_970.0), "60s");
        assert_eq!(format_duration_ms(3_690_000.0), "1h");
        assert_eq!(format_duration_ms(5_400_000.0), "1,5h");
        assert_eq!(format_duration_ms(-1.0), "—");
        assert_eq!(format_duration_ms(f64::NAN), "—");
    }

    #[test]
    fn truncate_mid() {
        assert_eq!(truncate_middle("short", 16, 7, 5), "short");
        assert_eq!(truncate_middle("", 16, 7, 5), "—");
        assert_eq!(truncate_middle("1234567890abcdefXYZ", 16, 7, 5), "1234567…efXYZ");
        // đúng biên: 16 ký tự không rút
        assert_eq!(truncate_middle("1234567890abcdef", 16, 7, 5), "1234567890abcdef");
    }
}
