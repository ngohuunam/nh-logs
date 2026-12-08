//! System tray (SPEC §9.2).
//!
//! - Windows: dùng crate `tray-icon` (chỉ kéo vào build Windows qua
//!   `[target.'cfg(windows)'.dependencies]` — môi trường Linux ở đây thiếu
//!   gtk3-dev/libappindicator nên không build/kiểm chứng được runtime tray;
//!   xem NOT_VERIFIED trong M1-REPORT).
//! - Nền tảng khác: `create()` trả None → app chạy không tray, đóng cửa sổ
//!   là thoát như bình thường.
//!
//! Menu: Mở NH Logs · Chỉ lỗi · Tạm dừng/Tiếp tục LIVE · Mở Web UI · Thoát.
//! Tooltip: `NH Logs — ● LIVE · n lỗi chưa xem` (app cập nhật qua set_status).
//!
//! KIẾN TRÚC SỰ KIỆN (sửa v0.1.3): bản cũ đọc sự kiện tray bằng try_recv
//! NGAY TRONG egui update() — khi cửa sổ ẩn xuống tray, update() ngừng
//! chạy (không còn frame nào được vẽ) nên sự kiện menu/click không bao
//! giờ được đọc: tray chết hoàn toàn, không mở lại/không thoát được.
//! Nay có một thread nghe riêng (spawn_event_pump) CHẶN trên receiver của
//! tray-icon, dịch sự kiện thành TrayAction, gửi qua mpsc cho app và đánh
//! thức egui bằng Context::request_repaint (Context là Send+Sync, gọi
//! được kể cả khi cửa sổ đang ẩn) — update() chỉ việc rút action ra xử lý.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Show,
    OnlyErrors,
    TogglePause,
    OpenWebUi,
    Quit,
}

#[cfg(windows)]
mod imp {
    use super::TrayAction;
    use std::sync::mpsc::Sender;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem};
    use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent};

    /// Slot Context egui dùng chung với app (app điền ở frame đầu) — pump
    /// gọi request_repaint qua đây để update() chạy dù cửa sổ đang ẩn.
    pub type CtxHandle = Arc<Mutex<Option<eframe::egui::Context>>>;

    pub struct TrayHandle {
        _tray: TrayIcon,
        id_show: String,
        id_errors: String,
        id_pause: String,
        id_webui: String,
        id_quit: String,
    }

    /// Icon tray = logo nh-logs 256×256 (src/icon.rs — cùng bản raster với
    /// icon cửa sổ; Windows tự thu nhỏ cho khay hệ thống). Giải mã fail thì
    /// fallback vòng tròn accent #2563EB vẽ tay như bản đầu.
    fn make_icon() -> Option<Icon> {
        if let Some((rgba, w, h)) = crate::icon::logo_rgba() {
            if let Ok(icon) = Icon::from_rgba(rgba, w, h) {
                return Some(icon);
            }
        }
        let (w, h) = (32u32, 32u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let dx = x as f32 - 15.5;
                let dy = y as f32 - 15.5;
                let d2 = dx * dx + dy * dy;
                let i = ((y * w + x) * 4) as usize;
                if d2 <= 14.0 * 14.0 {
                    rgba[i] = 0x25;
                    rgba[i + 1] = 0x63;
                    rgba[i + 2] = 0xEB;
                    rgba[i + 3] = 0xFF;
                    if d2 <= 4.5 * 4.5 {
                        rgba[i] = 0xFF;
                        rgba[i + 1] = 0xFF;
                        rgba[i + 2] = 0xFF;
                    }
                }
            }
        }
        Icon::from_rgba(rgba, w, h).ok()
    }

    pub fn create(tooltip: &str) -> Option<TrayHandle> {
        let show = MenuItem::with_id("show", "Mở NH Logs", true, None);
        let errors = MenuItem::with_id("only_errors", "Chỉ lỗi", true, None);
        let pause = MenuItem::with_id("toggle_pause", "Tạm dừng LIVE", true, None);
        let webui = MenuItem::with_id("open_webui", "Mở Web UI", true, None);
        let quit = MenuItem::with_id("quit", "Thoát", true, None);
        let menu = Menu::new();
        menu.append_items(&[
            &show,
            &errors,
            &pause,
            &webui,
            &tray_icon::menu::PredefinedMenuItem::separator(),
            &quit,
        ])
        .ok()?;
        let mut builder = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip(tooltip)
            .with_menu_on_left_click(false);
        if let Some(icon) = make_icon() {
            builder = builder.with_icon(icon);
        }
        let tray = builder.build().ok()?;
        Some(TrayHandle {
            _tray: tray,
            id_show: "show".to_string(),
            id_errors: "only_errors".to_string(),
            id_pause: "toggle_pause".to_string(),
            id_webui: "open_webui".to_string(),
            id_quit: "quit".to_string(),
        })
    }

    impl TrayHandle {
        pub fn set_tooltip(&mut self, text: &str) {
            let _ = self._tray.set_tooltip(Some(text));
        }

        /// Thread nghe sự kiện tray ĐỘC LẬP với egui update(): chặn trên
        /// MenuEvent::receiver() (recv_timeout để còn liếc TrayIconEvent),
        /// dịch thành TrayAction → mpsc → request_repaint đánh thức app.
        /// Chạy tới khi app đóng kênh (tiến trình sắp thoát). Double-click
        /// icon = Show.
        pub fn spawn_event_pump(&self, tx: Sender<TrayAction>, ctx_handle: CtxHandle) {
            let ids = (
                self.id_show.clone(),
                self.id_errors.clone(),
                self.id_pause.clone(),
                self.id_webui.clone(),
                self.id_quit.clone(),
            );
            std::thread::spawn(move || loop {
                let mut acted = false;
                match MenuEvent::receiver().recv_timeout(Duration::from_millis(200)) {
                    Ok(ev) => {
                        let id = ev.id().0.as_str();
                        let action = match id {
                            _ if id == ids.0 => Some(TrayAction::Show),
                            _ if id == ids.1 => Some(TrayAction::OnlyErrors),
                            _ if id == ids.2 => Some(TrayAction::TogglePause),
                            _ if id == ids.3 => Some(TrayAction::OpenWebUi),
                            _ if id == ids.4 => Some(TrayAction::Quit),
                            _ => None,
                        };
                        if let Some(a) = action {
                            acted = true;
                            if tx.send(a).is_err() {
                                return; // app đã đi — pump tự kết thúc
                            }
                        }
                    }
                    Err(_) => {} // timeout / disconnected: quay lại vòng lặp
                }
                while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
                    if let TrayIconEvent::DoubleClick { .. } = ev {
                        acted = true;
                        if tx.send(TrayAction::Show).is_err() {
                            return;
                        }
                    }
                }
                if acted {
                    if let Ok(slot) = ctx_handle.lock() {
                        if let Some(ctx) = slot.as_ref() {
                            ctx.request_repaint();
                        }
                    }
                }
            });
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::TrayAction;
    use std::sync::mpsc::Sender;
    use std::sync::{Arc, Mutex};

    pub type CtxHandle = Arc<Mutex<Option<eframe::egui::Context>>>;

    pub struct TrayHandle;

    pub fn create(_tooltip: &str) -> Option<TrayHandle> {
        None // không có tray ngoài Windows ở V1 (xem đầu file)
    }

    impl TrayHandle {
        pub fn set_tooltip(&mut self, _text: &str) {}
        /// Không có tray ngoài Windows → không có pump (app cũng chỉ gọi
        /// hàm này khi create() trả Some).
        pub fn spawn_event_pump(&self, _tx: Sender<TrayAction>, _ctx_handle: CtxHandle) {}
    }
}

pub use imp::{create, TrayHandle};
