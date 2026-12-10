//! Tự cập nhật từ GitHub Releases (v0.1.16) — chủ yêu cầu 2026-12-10:
//! "thêm tính năng cập nhật khi bấm cập nhật đi cho đỡ mất công tải".
//!
//! Repo ngohuunam/nh-logs là PRIVATE nên mọi lời gọi đều cần token
//! GitHub chỉ-đọc do chủ dán một lần trong Cấu hình (fine-grained PAT,
//! quyền Contents: Read-only, giới hạn đúng repo nh-logs). Token chỉ
//! nằm trong config.json trên máy chủ, không nhúng vào exe.
//!
//! Luồng: kiểm tra release mới nhất → tải asset exe về cùng thư mục
//! với exe đang chạy → đổi tên exe đang chạy thành *.old.exe (Windows
//! cho đổi tên file đang chạy, chỉ cấm ghi đè) → đưa exe mới vào đúng
//! tên cũ → khởi động bản mới → bản cũ tự thoát. Lần mở sau dọn file
//! *.old.exe còn sót.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

const LATEST_URL: &str = "https://api.github.com/repos/ngohuunam/nh-logs/releases/latest";

#[derive(Debug, Clone, PartialEq)]
pub struct ReleaseInfo {
    pub tag: String,
    pub asset_url: String,
    pub size: u64,
}

/// So sánh version dạng "v0.1.15" / "0.1.15" theo từng số.
pub fn is_newer(tag: &str, current: &str) -> bool {
    fn parse(v: &str) -> Vec<u64> {
        v.trim()
            .trim_start_matches('v')
            .split('.')
            .map(|p| p.parse::<u64>().unwrap_or(0))
            .collect()
    }
    let a = parse(tag);
    let b = parse(current);
    for i in 0..a.len().max(b.len()) {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x != y {
            return x > y;
        }
    }
    false
}

fn client(timeout_secs: u64) -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .user_agent(concat!("nh-logs/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("Không tạo được HTTP client: {e}"))
}

/// Kiểm tra release mới nhất. Ok(Some) = có bản mới hơn bản đang chạy,
/// Ok(None) = đã mới nhất, Err = lỗi mạng/token (chuỗi để hiện cho chủ).
pub fn check_latest(token: &str) -> Result<Option<ReleaseInfo>, String> {
    if token.trim().is_empty() {
        return Err(
            "Chưa có token GitHub — dán vào ô 'Token GitHub (cập nhật)' trong Cấu hình"
                .to_string(),
        );
    }
    let resp = client(15)?
        .get(LATEST_URL)
        .header("Authorization", format!("Bearer {}", token.trim()))
        .header("Accept", "application/vnd.github+json")
        .send()
        .map_err(|e| format!("Không gọi được GitHub: {e}"))?;
    let status = resp.status();
    if status.as_u16() == 401 || status.as_u16() == 403 {
        return Err(format!(
            "GitHub từ chối token (HTTP {}) — kiểm tra token trong Cấu hình",
            status.as_u16()
        ));
    }
    if status.as_u16() == 404 {
        // GitHub giấu repo private bằng 404 khi token không có quyền
        // vào repo đó — nói rõ để chủ sửa đúng chỗ.
        return Err(
            "GitHub trả HTTP 404 — token chưa có quyền vào repo nh-logs (kiểm tra Repository access chọn nh-logs + Contents: Read-only)"
                .to_string(),
        );
    }
    if !status.is_success() {
        return Err(format!("GitHub trả HTTP {}", status.as_u16()));
    }
    let body: serde_json::Value = resp
        .json()
        .map_err(|e| format!("Đọc phản hồi GitHub thất bại: {e}"))?;
    let tag = body["tag_name"].as_str().unwrap_or("").to_string();
    if tag.is_empty() || !is_newer(&tag, env!("CARGO_PKG_VERSION")) {
        return Ok(None);
    }
    let assets = body["assets"].as_array().cloned().unwrap_or_default();
    for a in &assets {
        let name = a["name"].as_str().unwrap_or("");
        if name.ends_with("windows-x64.exe") {
            return Ok(Some(ReleaseInfo {
                tag,
                asset_url: a["url"].as_str().unwrap_or("").to_string(),
                size: a["size"].as_u64().unwrap_or(0),
            }));
        }
    }
    Err(format!("Release {tag} không có file exe Windows"))
}

/// Tải asset về `dest`, gọi `progress` với % đã tải (0–100).
pub fn download(
    token: &str,
    asset_url: &str,
    dest: &Path,
    mut progress: impl FnMut(u8),
) -> Result<(), String> {
    let mut resp = client(180)?
        .get(asset_url)
        .header("Authorization", format!("Bearer {}", token.trim()))
        .header("Accept", "application/octet-stream")
        .send()
        .map_err(|e| format!("Không tải được bản mới: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Tải bản mới: GitHub trả HTTP {}", resp.status().as_u16()));
    }
    let total = resp.content_length().unwrap_or(0);
    let mut file = std::fs::File::create(dest)
        .map_err(|e| format!("Không tạo được file tạm {}: {e}", dest.display()))?;
    let mut buf = [0u8; 64 * 1024];
    let mut done: u64 = 0;
    let mut last_pct: i32 = -1;
    loop {
        let n = resp
            .read(&mut buf)
            .map_err(|e| format!("Đứt kết nối khi tải: {e}"))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])
            .map_err(|e| format!("Ghi file tạm thất bại: {e}"))?;
        done += n as u64;
        if total > 0 {
            let pct = (done * 100 / total) as i32;
            if pct != last_pct {
                last_pct = pct;
                progress(pct as u8);
            }
        }
    }
    file.flush().ok();
    if total > 0 && done != total {
        return Err(format!("Tải thiếu: {done}/{total} bytes"));
    }
    progress(100);
    Ok(())
}

fn old_exe_path(exe: &Path) -> PathBuf {
    let name = exe
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "nh-logs.exe".to_string());
    let old_name = match name.strip_suffix(".exe") {
        Some(stem) => format!("{stem}.old.exe"),
        None => format!("{name}.old"),
    };
    exe.with_file_name(old_name)
}

/// Đường dẫn file tạm để tải bản mới — cùng thư mục với exe đang chạy
/// để bước đổi tên cuối cùng không qua ổ đĩa khác.
pub fn update_tmp_path() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("Không tìm thấy exe hiện tại: {e}"))?;
    Ok(exe.with_file_name("nh-logs-update.tmp.exe"))
}

/// Thay exe đang chạy bằng bản đã tải rồi khởi động lại vào bản mới.
/// Thành công thì hàm này KHÔNG trả về (process::exit).
pub fn apply_and_restart(downloaded: &Path) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("Không tìm thấy exe hiện tại: {e}"))?;
    let old = old_exe_path(&exe);
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old)
        .map_err(|e| format!("Không đổi tên được exe cũ: {e}"))?;
    if let Err(e) = std::fs::rename(downloaded, &exe) {
        // Gỡ lại trạng thái cũ để app vẫn chạy được như trước.
        let _ = std::fs::rename(&old, &exe);
        return Err(format!("Không đưa được exe mới vào chỗ: {e}"));
    }
    crate::log::line(&format!(
        "update applied: {} -> restart",
        exe.display()
    ));
    std::process::Command::new(&exe)
        .spawn()
        .map_err(|e| format!("Không khởi động được bản mới: {e}"))?;
    std::process::exit(0);
}

/// Dọn file *.old.exe còn sót từ lần cập nhật trước (gọi lúc mở app).
pub fn cleanup_old() {
    if let Ok(exe) = std::env::current_exe() {
        let old = old_exe_path(&exe);
        if old.exists() {
            let _ = std::fs::remove_file(&old);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::is_newer;

    #[test]
    fn version_compare() {
        assert!(is_newer("v0.1.16", "0.1.15"));
        assert!(is_newer("v0.2.0", "0.1.15"));
        assert!(is_newer("v1.0.0", "0.9.9"));
        assert!(!is_newer("v0.1.15", "0.1.15"));
        assert!(!is_newer("v0.1.14", "0.1.15"));
        assert!(!is_newer("v0.1.9", "0.1.15"));
    }
}
