//! Logo nh-logs — biến thể "cột phải tách 3 đoạn log" của logo NH Router
//! (nguồn vector: `assets/logo/nh-logs-logo.svg`; bản raster nhúng vào binary
//! là `assets/logo/nh-logs-256.png`, render bằng cairosvg + Pillow).
//!
//! Một loader duy nhất phục vụ cả hai nơi cần icon dạng RGBA:
//! - icon cửa sổ eframe (`main.rs` → `ViewportBuilder::with_icon`),
//! - icon tray Windows (`tray.rs` → `tray_icon::Icon::from_rgba`).
//!
//! Icon EXE Windows không đi qua module này: `build.rs` + winresource gắn
//! `assets/logo/nh-logs-icon.ico` vào tài nguyên PE lúc build trên Windows.

/// PNG 256×256 của logo, nhúng tĩnh vào binary.
static LOGO_PNG: &[u8] = include_bytes!("../assets/logo/nh-logs-256.png");

/// Giải mã logo sang RGBA thô. Trả `(rgba, width, height)`; `None` nếu PNG
/// nhúng lỗi (không thể xảy ra với file đã kiểm chứng — caller tự fallback).
pub fn logo_rgba() -> Option<(Vec<u8>, u32, u32)> {
    let img = image::load_from_memory(LOGO_PNG).ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    Some((img.into_raw(), w, h))
}
