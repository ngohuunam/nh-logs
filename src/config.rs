//! Cấu hình app — JSON đơn giản tại thư mục config của OS:
//! Linux: `$XDG_CONFIG_HOME/nh-logs/config.json` hoặc `~/.config/nh-logs/config.json`
//! Windows: `%APPDATA%\nh-logs\config.json`

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Một tab log đã nhớ (v0.1.22): chế độ + toàn bộ bộ lọc riêng của tab.
/// Tên rỗng = tự sinh từ bộ lọc; có tên = chủ đã đổi tên bằng bấm đúp.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TabCfg {
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_view_mode")]
    pub view_mode: String,
    #[serde(default)]
    pub q: String,
    #[serde(default)]
    pub outcome: String,
    #[serde(default)]
    pub leg_id: String,
    #[serde(default)]
    pub cache_status: String,
    #[serde(default)]
    pub request_type: String,
    #[serde(default, alias = "client_id", deserialize_with = "read_client_ids")]
    pub client_ids: Vec<String>,
    #[serde(default)]
    pub error_class: String,
    #[serde(default)]
    pub tag_filter: String,
    #[serde(default = "default_since_preset")]
    pub since_preset: String,
    #[serde(default)]
    pub triage: [bool; 7],
    /// Trang đang xem của tab (khôi phục khi mở lại app).
    #[serde(default = "default_page")]
    pub page: i64,
    /// Request đang mở panel chi tiết trong tab (rỗng = panel đóng).
    #[serde(default)]
    pub panel_request_id: String,
    /// Lượt đang mở rộng (session_id, turn_id) trong tab Lượt.
    #[serde(default)]
    pub expanded: Option<(String, String)>,
}

// Config trước đây lưu một chuỗi, kể cả chuỗi rỗng (= không lọc).
fn read_client_ids<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Ids {
        One(String),
        Many(Vec<String>),
    }
    let ids = match Ids::deserialize(d)? {
        Ids::One(id) => vec![id],
        Ids::Many(ids) => ids,
    };
    let mut seen = std::collections::HashSet::new();
    Ok(ids.into_iter().map(|id| id.trim().to_owned())
        .filter(|id| !id.is_empty() && seen.insert(id.clone())).collect())
}

fn default_page() -> i64 {
    1
}

/// Trạng thái một cột bảng (v0.1.22): hiện/ẩn + độ rộng chủ đã kéo
/// (None = mặc định; cột co giãn tự hấp thụ phần thừa).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColCfg {
    pub id: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    #[serde(default)]
    pub width: Option<f32>,
}

/// Cách giữ hàng chọn khi bảng Requests nhận dữ liệu mới.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectionMode {
    FixedPos,
    #[default]
    #[serde(other)]
    StickyRow,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// Phiên bản cuối đã đóng Changelog; config cũ chưa có = chưa xem.
    #[serde(default)]
    pub changelog_seen_version: String,
    #[serde(default)]
    pub selection_mode: SelectionMode,
    #[serde(default = "default_base_url")]
    pub base_url: String,
    #[serde(default = "default_page_size")]
    pub page_size: i64,
    /// true = người dùng đã tự chọn số dòng/trang ở UI (thanh phân trang
    /// hoặc Cấu hình). false/thiếu = chưa từng chọn — `page_size` khi đó
    /// có thể chỉ là mặc định cũ 50 đã ghi ra đĩa. Migration một lần
    /// (page25-a) chỉ đổi 50→25 khi cờ này còn false; xem
    /// `migrate_page_size_to_25`.
    #[serde(default)]
    pub page_size_chosen: bool,
    /// "auto" | "light" | "dark"
    #[serde(default = "default_theme")]
    pub theme: String,
    /// Chỉ đặt khi daemon bật NH_ADMIN_TOKEN. T-AUTH-2 CHƯA verify được cách
    /// backend trích token nên trường này hiện KHÔNG được gửi đi (xem
    /// M1-REPORT NOT_VERIFIED) — giữ trong config để khỏi phải thêm sau.
    #[serde(default)]
    pub admin_token: String,
    /// Toast khi có final_error mới qua SSE (SPEC §9.1) — mặc định BẬT (D5).
    #[serde(default = "default_true")]
    pub toast_on_final_error: bool,
    #[serde(default)]
    pub start_in_tray: bool,
    /// Chế độ xem gần nhất: "requests" | "turns" (SPEC §10 — nhớ, không hỏi lại).
    #[serde(default = "default_view_mode")]
    pub view_mode: String,
    /// Preset khoảng gần nhất: "" | "1h" | "24h" | "7d" | "30d" | "60d".
    /// Mặc định "1h" như Web UI (DEFAULT_LOGS_FILTER.since = "1h" từ v0.5.11).
    #[serde(default = "default_since_preset")]
    pub since_preset: String,
    // ---- v0.1.9: nhớ TOÀN BỘ bộ lọc + LIVE + hình học cửa sổ ----
    // Chủ phàn nàn mỗi lần mở app phải cấu hình lại. Các trường dưới đây
    // được app đồng bộ tự động (sync_persisted_state) và khôi phục khi mở.
    #[serde(default)]
    pub outcome: String,
    #[serde(default)]
    pub leg_id: String,
    #[serde(default)]
    pub cache_status: String,
    #[serde(default)]
    pub request_type: String,
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub error_class: String,
    #[serde(default)]
    pub tag_filter: String,
    #[serde(default)]
    pub triage: [bool; 7],
    #[serde(default = "default_true")]
    pub live_on: bool,
    #[serde(default)]
    pub win_x: Option<f32>,
    #[serde(default)]
    pub win_y: Option<f32>,
    #[serde(default)]
    pub win_w: Option<f32>,
    #[serde(default)]
    pub win_h: Option<f32>,
    /// v0.1.13: chế độ thu nhỏ (chỉ 3 dòng log + nền trong suốt 65%).
    #[serde(default)]
    pub mini_mode: bool,
    /// v0.1.16: token GitHub chỉ-đọc (fine-grained PAT, Contents:
    /// Read-only, giới hạn repo nh-logs) để tự cập nhật từ Releases
    /// của repo private. Chủ dán một lần trong Cấu hình; rỗng = tắt
    /// kiểm tra cập nhật tự động.
    #[serde(default)]
    pub github_token: String,
    /// v0.1.20: nhà cung cấp dịch thông báo lỗi: "google" | "bing" | "ai".
    #[serde(default = "default_translate_provider")]
    pub translate_provider: String,
    /// v0.1.20: endpoint AI tương thích OpenAI (chat completions) để
    /// dịch, ví dụ http://127.0.0.1:8000/v1/chat/completions (NH Router)
    /// hoặc https://api.openai.com/v1/chat/completions.
    #[serde(default)]
    pub translate_ai_url: String,
    /// v0.1.20: API key cho endpoint AI (Bearer); rỗng = không gửi.
    #[serde(default)]
    pub translate_ai_key: String,
    /// v0.1.20: tên model cho endpoint AI.
    #[serde(default)]
    pub translate_ai_model: String,
    /// v0.1.20: giao thức endpoint AI: "chat" (chat completions) hoặc
    /// "responses" (OpenAI Responses API, /v1/responses).
    #[serde(default = "default_translate_ai_protocol")]
    pub translate_ai_protocol: String,
    /// v0.1.22: các tab log + tab đang mở. Rỗng = config cũ, app tự
    /// dựng một tab từ các trường bộ lọc đơn ở trên.
    #[serde(default)]
    pub tabs: Vec<TabCfg>,
    #[serde(default)]
    pub active_tab: usize,
    /// Độ rộng panel chi tiết dính phải (kéo vách ngăn để đổi).
    #[serde(default = "default_detail_width")]
    pub detail_width: f32,
    /// Hiện/ẩn + độ rộng cột, riêng cho bảng Request và bảng Lượt.
    #[serde(default)]
    pub req_cols: Vec<ColCfg>,
    #[serde(default)]
    pub turn_cols: Vec<ColCfg>,
    /// Client đã thấy (client_id, tên hiển thị) — nguồn cho dropdown
    /// lọc Client theo tên, không bắt gõ mã nội bộ.
    #[serde(default)]
    pub known_clients: Vec<(String, String)>,
}

fn default_detail_width() -> f32 {
    460.0
}

fn default_since_preset() -> String {
    "1h".to_string()
}

fn default_true() -> bool {
    true
}
fn default_view_mode() -> String {
    "requests".to_string()
}

fn default_base_url() -> String {
    "http://127.0.0.1:8000".to_string()
}
fn default_page_size() -> i64 {
    25
}
fn default_translate_ai_protocol() -> String {
    "chat".to_string()
}

fn default_translate_provider() -> String {
    "google".to_string()
}

fn default_theme() -> String {
    "auto".to_string()
}

impl Default for Config {
    fn default() -> Self {
        Self {
            changelog_seen_version: String::new(),
            selection_mode: SelectionMode::default(),
            base_url: default_base_url(),
            page_size: default_page_size(),
            page_size_chosen: false,
            theme: default_theme(),
            admin_token: String::new(),
            toast_on_final_error: true,
            start_in_tray: false,
            view_mode: default_view_mode(),
            since_preset: default_since_preset(),
            outcome: String::new(),
            leg_id: String::new(),
            cache_status: String::new(),
            request_type: String::new(),
            client_id: String::new(),
            error_class: String::new(),
            tag_filter: String::new(),
            triage: [false; 7],
            live_on: true,
            win_x: None,
            win_y: None,
            win_w: None,
            win_h: None,
            mini_mode: false,
            github_token: String::new(),
            translate_provider: default_translate_provider(),
            translate_ai_url: String::new(),
            translate_ai_key: String::new(),
            translate_ai_model: String::new(),
            translate_ai_protocol: default_translate_ai_protocol(),
            tabs: Vec::new(),
            active_tab: 0,
            detail_width: default_detail_width(),
            req_cols: Vec::new(),
            turn_cols: Vec::new(),
            known_clients: Vec::new(),
        }
    }
}

/// Thư mục export dự phòng (khi không có native save-dialog): <config>/exports.
pub fn exports_dir() -> PathBuf {
    config_dir().join("exports")
}

pub fn config_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            return PathBuf::from(appdata).join("nh-logs");
        }
    }
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("nh-logs");
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".config").join("nh-logs")
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.json")
}

/// Đọc config; thiếu file -> tạo file mặc định rồi trả mặc định.
/// Lỗi parse -> dùng mặc định (không crash), giữ nguyên file lỗi.
/// Migration một lần page25-a: mặc định đổi 50→25, nhưng config cũ đã
/// ghi sẵn `page_size: 50` ra đĩa nên đổi default thôi chưa đủ. Chỉ
/// migrate khi người dùng CHƯA từng tự chọn (cờ `page_size_chosen`
/// false — config cũ thiếu trường này) mà giá trị lại đúng mặc định cũ
/// 50: chuyển 25 và đặt cờ true để migration chạy đúng một lần, không
/// đè lựa chọn sau này. Giá trị khác 50, hoặc đã có cờ, giữ nguyên.
/// Trả true nếu có thay đổi (caller lưu lại config đã migrate).
pub fn migrate_page_size_to_25(cfg: &mut Config) -> bool {
    if !cfg.page_size_chosen && cfg.page_size == 50 {
        cfg.page_size = 25;
        cfg.page_size_chosen = true;
        true
    } else {
        false
    }
}

pub fn load() -> Config {
    let path = config_path();
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            let mut cfg: Config = serde_json::from_str(&text).unwrap_or_default();
            if migrate_page_size_to_25(&mut cfg) {
                let _ = save(&cfg);
            }
            cfg
        }
        Err(_) => {
            let cfg = Config::default();
            let _ = save(&cfg);
            cfg
        }
    }
}

/// F7 (perffix-g): ghi nguyên tử qua file tạm cùng thư mục + rename —
/// tiến trình chết/reset giữa lần ghi không để lại config.json rỗng,
/// và lần lưu sau vẫn ghi đè file hỏng như trước.
pub fn save(cfg: &Config) -> std::io::Result<()> {
    let dir = config_dir();
    std::fs::create_dir_all(&dir)?;
    let text = serde_json::to_string_pretty(cfg).unwrap_or_default();
    let path = config_path();
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, &path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_page_size_is_25() {
        assert_eq!(default_page_size(), 25);
        let cfg = Config::default();
        assert_eq!(cfg.page_size, 25);
        assert!(!cfg.page_size_chosen);
    }

    #[test]
    fn missing_page_size_defaults_to_25() {
        let cfg: Config = serde_json::from_str("{}").expect("parse empty config");
        assert_eq!(cfg.page_size, 25);
        assert!(!cfg.page_size_chosen);
    }

    #[test]
    fn legacy_50_without_flag_migrates_to_25_once() {
        let mut cfg: Config =
            serde_json::from_str(r#"{"page_size":50}"#).expect("parse legacy config");
        assert!(!cfg.page_size_chosen, "config cũ thiếu cờ");
        assert!(migrate_page_size_to_25(&mut cfg), "50 chưa chọn phải migrate");
        assert_eq!(cfg.page_size, 25);
        assert!(cfg.page_size_chosen, "đặt cờ để chỉ migrate một lần");
        assert!(!migrate_page_size_to_25(&mut cfg), "chạy lại không đổi nữa");
        assert_eq!(cfg.page_size, 25);
    }

    #[test]
    fn legacy_other_page_sizes_are_kept() {
        for ps in [25i64, 100] {
            let mut cfg: Config = serde_json::from_str(&format!(r#"{{"page_size":{ps}}}"#))
                .expect("parse legacy config");
            assert!(!migrate_page_size_to_25(&mut cfg), "{ps} phải giữ nguyên");
            assert_eq!(cfg.page_size, ps);
            assert!(!cfg.page_size_chosen);
        }
    }

    #[test]
    fn explicitly_chosen_50_is_kept() {
        let mut cfg: Config =
            serde_json::from_str(r#"{"page_size":50,"page_size_chosen":true}"#)
                .expect("parse config đã chọn 50");
        assert!(!migrate_page_size_to_25(&mut cfg), "đã chọn tay thì giữ 50");
        assert_eq!(cfg.page_size, 50);
        assert!(cfg.page_size_chosen);
    }
}
