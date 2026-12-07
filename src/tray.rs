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
    use tray_icon::menu::{Menu, MenuEvent, MenuItem};
    use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent};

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

        /// Đọc sự kiện menu/click icon đang chờ (không chặn).
        pub fn poll_action(&mut self) -> Option<TrayAction> {
            if let Ok(ev) = MenuEvent::receiver().try_recv() {
                let id = ev.id().0.as_str();
                return match id {
                    _ if id == self.id_show => Some(TrayAction::Show),
                    _ if id == self.id_errors => Some(TrayAction::OnlyErrors),
                    _ if id == self.id_pause => Some(TrayAction::TogglePause),
                    _ if id == self.id_webui => Some(TrayAction::OpenWebUi),
                    _ if id == self.id_quit => Some(TrayAction::Quit),
                    _ => None,
                };
            }
            if let Ok(ev) = TrayIconEvent::receiver().try_recv() {
                if let TrayIconEvent::DoubleClick { .. } = ev {
                    return Some(TrayAction::Show);
                }
            }
            None
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::TrayAction;

    pub struct TrayHandle;

    pub fn create(_tooltip: &str) -> Option<TrayHandle> {
        None // không có tray ngoài Windows ở V1 (xem đầu file)
    }

    impl TrayHandle {
        pub fn set_tooltip(&mut self, _text: &str) {}
        pub fn poll_action(&mut self) -> Option<TrayAction> {
            None
        }
    }
}

pub use imp::{create, TrayHandle};
