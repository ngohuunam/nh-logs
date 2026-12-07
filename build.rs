//! Build script: gắn icon vào file .exe khi build cho Windows.
//!
//! - `winresource` chỉ được khai báo ở `[target.'cfg(windows)'.build-dependencies]`
//!   và khối dưới đây chỉ biên dịch khi build script chạy trên host Windows
//!   (CI windows-latest) — build Linux hoàn toàn không bị ảnh hưởng.
//! - Icon nguồn: `assets/logo/nh-logs-icon.ico` (đa kích thước 16–256).

fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/logo/nh-logs-icon.ico");
        res.compile()
            .expect("winresource: gắn icon nh-logs-icon.ico vào exe thất bại");
    }
}
