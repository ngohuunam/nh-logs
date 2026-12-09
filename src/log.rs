//! Log chẩn đoán tối giản ghi vào <config_dir>/nh-logs.log (append).
//! Mục đích: truy vết các đường không tự kiểm chứng được từ xa (tray
//! Windows, vòng đời cửa sổ) — mỗi dòng: epoch giây + nội dung. Ghi lỗi
//! thì bỏ qua lặng lẽ: log không bao giờ được làm app chết.

use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn log_path() -> std::path::PathBuf {
    crate::config::config_dir().join("nh-logs.log")
}

pub fn line(msg: &str) {
    let dir = crate::config::config_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path())
    {
        let _ = writeln!(f, "{ts:.3} {msg}");
    }
}
