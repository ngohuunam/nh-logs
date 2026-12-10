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
    /// v0.1.10: subclass proc Win32 đã tự ẩn cửa sổ khi bắt WM_CLOSE —
    /// action này chỉ để app đồng bộ cờ window_hidden.
    HideToTray,
    /// v0.1.13: bật/tắt chế độ thu nhỏ.
    ToggleMini,
}

/// ID cố định của các mục menu tray — dùng chung cho create(), thread
/// pump và đường poll trực tiếp trong update() (v0.1.4).
pub const ID_SHOW: &str = "show";
pub const ID_ERRORS: &str = "only_errors";
pub const ID_PAUSE: &str = "toggle_pause";
pub const ID_WEBUI: &str = "open_webui";
pub const ID_QUIT: &str = "quit";
pub const ID_MINI: &str = "toggle_mini";

/// Tiêu đề cửa sổ DUY NHẤT của app, kèm version (chủ yêu cầu
/// 2026-12-09): mọi ảnh chụp / log đều tự khai đang chạy bản nào, hết
/// cảnh đoán version. Mọi chỗ tìm cửa sổ theo tiêu đề (watcher,
/// subclass, Win32 show) đều phải dùng hàm này.
pub fn window_title() -> String {
    format!("NH Logs v{}", env!("CARGO_PKG_VERSION"))
}

/// Đặt độ mờ TOÀN CỬA SỔ (1.0 = đặc, 0.65 = trong suốt 35% — chế độ
/// thu nhỏ v0.1.13). egui 0.29 không có ViewportCommand cho opacity
/// nên Windows làm thẳng bằng Win32 layered window (xem imp); nền tảng
/// khác là no-op (thu nhỏ vẫn chạy, chỉ không trong suốt).
pub fn set_window_opacity(alpha: f32) {
    #[cfg(windows)]
    imp::set_window_opacity(alpha);
    #[cfg(not(windows))]
    let _ = alpha;
}

/// Hiện cửa sổ chính bằng Win32 (đường pump tray dùng) — cho các
/// nơi khác trong app cần kéo cửa sổ lên, vd bấm vào thẻ toast khi
/// cửa sổ đang thu ở tray. Ngoài Windows: no-op, trả false.
pub fn show_main_window() -> bool {
    #[cfg(windows)]
    {
        imp::win32_show_main_window()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Ẩn cửa sổ chính xuống tray bằng Win32 trực tiếp (SW_HIDE) — đường
/// ẩn CHÍNH từ v0.1.15. Lý do không trông cậy ViewportCommand::
/// Visible(false) nữa: winit 0.30 áp thay đổi hiển thị theo DIFF của
/// cờ VISIBLE nó tự cache (window_state.rs set_window_flags/
/// apply_diff — diff rỗng thì return, không gọi ShowWindow). Cửa sổ
/// được hiện bằng ShowWindow thô ở thread pump (tray Show) nên cache
/// của winit vẫn là "ẩn" trong khi cửa sổ đang hiện thật → lệnh
/// Visible(false) của egui thành no-op vĩnh viễn: bấm X không ẩn
/// được nữa (log chủ gửi 2026-12-10 21:16, handler chạy 4 lần, cửa
/// sổ đứng nguyên). Ẩn cũng phải đi đường thô như hiện.
pub fn hide_main_window() -> bool {
    #[cfg(windows)]
    {
        imp::win32_hide_main_window()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn action_for_id(id: &str) -> Option<TrayAction> {
    match id {
        ID_SHOW => Some(TrayAction::Show),
        ID_ERRORS => Some(TrayAction::OnlyErrors),
        ID_PAUSE => Some(TrayAction::TogglePause),
        ID_WEBUI => Some(TrayAction::OpenWebUi),
        ID_QUIT => Some(TrayAction::Quit),
        ID_MINI => Some(TrayAction::ToggleMini),
        _ => None,
    }
}

/// Mở URL bằng trình duyệt mặc định — dùng chung cho menu tray (thread
/// pump tự mở, không chờ egui update) và nút trong app (app.rs).
pub fn open_url(url: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        std::process::Command::new("rundll32")
            .arg("url.dll,FileProtocolHandler")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Không mở được trình duyệt (rundll32): {e}"))
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Không mở được trình duyệt (open): {e}"))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Không mở được trình duyệt (xdg-open): {e}"))
    }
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
    }

    // ---- Win32 FFI trực tiếp (v0.1.6) ----
    // Bằng chứng log v0.1.5: ViewportCommand gửi từ thread pump KHÔNG
    // hiện lại được cửa sổ — lệnh egui chỉ được áp khi có frame, mà
    // viewport invisible thì không có frame nào chạy. ShowWindow qua
    // user32 tác động thẳng ở mức OS, không qua egui/winit: cửa sổ hiện
    // → winit nhận sự kiện hiển thị → frame chạy lại → update() rút nốt
    // action trong kênh để đồng bộ state.
    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(class_name: *const u16, window_name: *const u16) -> isize;
        fn ShowWindow(hwnd: isize, cmd_show: i32) -> i32;
        fn SetForegroundWindow(hwnd: isize) -> i32;
        fn BringWindowToTop(hwnd: isize) -> i32;
        fn GetWindowThreadProcessId(hwnd: isize, process_id: *mut u32) -> u32;
        fn IsIconic(hwnd: isize) -> i32;
        fn IsWindowVisible(hwnd: isize) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcessId() -> u32;
    }

    const SW_SHOW: i32 = 5;
    const SW_RESTORE: i32 = 9;
    const SW_HIDE: i32 = 0;

    // ---- Chặn nút X ở mức Win32 (v0.1.10) ----
    // Bằng chứng log v0.1.6 (chủ gửi 2026-12-09): bấm X trên cửa sổ
    // chính KHÔNG có dòng close nào trong log — sự kiện đóng qua
    // egui close_requested không tới được app trong phiên đó (cùng họ
    // lỗi "lệnh qua egui không áp khi cần" như vụ Show). Bài học rút ra
    // từ v0.1.6: việc sống còn của cửa sổ thì làm thẳng ở mức OS.
    // SetWindowSubclass gắn một proc vào đúng HWND của app: gặp WM_CLOSE
    // (nút X, Alt+F4, menu hệ thống, nút đóng trên taskbar preview —
    // tất cả đều dồn về WM_CLOSE) thì SW_HIDE ngay tại chỗ rồi báo app
    // qua kênh tray để đồng bộ state; KHÔNG chuyển WM_CLOSE xuống
    // winit/egui nữa nên không đường nào nuốt được. Mọi message khác đi
    // qua DefSubclassProc như bình thường. Thoát thật không qua WM_CLOSE
    // (Quit của pump = process::exit, nút Thoát của app =
    // ViewportCommand::Close + exit) nên không bị chặn nhầm.
    // v0.1.15: bỏ comctl32 SetWindowSubclass — trên máy chủ nó không
    // chặn được cú bấm X nào (log 2026-12-10: handler egui vẫn nhận
    // close_requested, không một dòng subclass nào xuất hiện) mà
    // không rõ ok=0 hay gắn nhầm. Thay bằng tráo window proc cổ điển
    // SetWindowLongPtrW (user32 thuần, không phụ thuộc manifest/
    // comctl32 v6): proc của mình chạy trước, message không liên
    // quan chuyển tiếp cho proc gốc của winit qua CallWindowProcW.
    #[link(name = "user32")]
    extern "system" {
        fn SetWindowLongPtrW(hwnd: isize, index: i32, new_long: isize) -> isize;
        fn GetWindowLongPtrW(hwnd: isize, index: i32) -> isize;
        fn CallWindowProcW(
            prev: isize,
            hwnd: isize,
            msg: u32,
            wparam: usize,
            lparam: isize,
        ) -> isize;
    }

    const GWLP_WNDPROC: i32 = -4;
    /// Proc gốc của winit, lưu lại để chuyển tiếp mọi message khác.
    static ORIG_PROC: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

    const WM_CLOSE: u32 = 0x0010;
    const WM_SYSCOMMAND: u32 = 0x0112;
    const SC_CLOSE: usize = 0xF060;

    static CLOSE_TX: Mutex<Option<Sender<TrayAction>>> = Mutex::new(None);
    static CLOSE_CTX: Mutex<Option<CtxHandle>> = Mutex::new(None);

    unsafe extern "system" fn close_subclass_proc(
        hwnd: isize,
        msg: u32,
        wparam: usize,
        lparam: isize,
    ) -> isize {
        // WM_CLOSE là đường chuẩn, nhưng cú bấm X đi qua WM_SYSCOMMAND/
        // SC_CLOSE TRƯỚC và chỉ thành WM_CLOSE nếu window proc gốc gọi
        // DefWindowProc — chặn cả hai điểm, điểm nào tới trước thì xử,
        // IsWindowVisible làm chốt chống xử trùng (v0.1.11).
        let is_close = msg == WM_CLOSE || (msg == WM_SYSCOMMAND && (wparam & 0xFFF0) == SC_CLOSE);
        if is_close {
            if IsWindowVisible(hwnd) == 0 {
                return 0;
            }
            ShowWindow(hwnd, SW_HIDE);
            crate::log::line("win32 subclass: close -> hidden to tray");
            if let Ok(slot) = CLOSE_TX.lock() {
                if let Some(tx) = slot.as_ref() {
                    let _ = tx.send(TrayAction::HideToTray);
                }
            }
            if let Ok(slot) = CLOSE_CTX.lock() {
                if let Some(handle) = slot.as_ref() {
                    if let Ok(ctx_slot) = handle.lock() {
                        if let Some(ctx) = ctx_slot.as_ref() {
                            ctx.request_repaint();
                        }
                    }
                }
            }
            return 0;
        }
        CallWindowProcW(
            ORIG_PROC.load(std::sync::atomic::Ordering::SeqCst),
            hwnd,
            msg,
            wparam,
            lparam,
        )
    }

    /// Tìm HWND cửa sổ chính (tiêu đề "NH Logs" + khớp PID), 0 nếu chưa có.
    fn find_main_hwnd() -> isize {
        let title: Vec<u16> = super::window_title().encode_utf16().chain(std::iter::once(0)).collect();
        let hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
        if hwnd == 0 {
            return 0;
        }
        let mut pid: u32 = 0;
        let me = unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid);
            GetCurrentProcessId()
        };
        if pid == me { hwnd } else { 0 }
    }

    #[link(name = "user32")]
    extern "system" {
        fn GetWindowLongW(hwnd: isize, index: i32) -> i32;
        fn SetWindowLongW(hwnd: isize, index: i32, new_long: i32) -> i32;
        fn SetLayeredWindowAttributes(hwnd: isize, key: u32, alpha: u8, flags: u32) -> i32;
    }

    const GWL_EXSTYLE: i32 = -20;
    const WS_EX_LAYERED: i32 = 0x0008_0000;
    const LWA_ALPHA: u32 = 0x2;

    /// Đặt độ mờ cửa sổ qua layered window (WS_EX_LAYERED +
    /// LWA_ALPHA). Chạy ở thread riêng chờ HWND xuất hiện (tối đa ~5s)
    /// để gọi lúc nào cũng được, kể cả ngay frame đầu. alpha 1.0 giữ
    /// nguyên cờ layered với alpha 255 — gỡ cờ gây chớp không cần thiết.
    pub fn set_window_opacity(alpha: f32) {
        std::thread::spawn(move || {
            let mut hwnd = 0isize;
            for _ in 0..500 {
                hwnd = find_main_hwnd();
                if hwnd != 0 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            if hwnd == 0 {
                crate::log::line("window opacity: window not found");
                return;
            }
            let byte = (alpha.clamp(0.05, 1.0) * 255.0) as u8;
            // Áp 3 nhịp (0ms / +250ms / +750ms): thắng cuộc đua với
            // winit khi nó xử lý lệnh Decorations đổi style cửa sổ
            // ngay sau đó — áp một lần duy nhất có thể bị ghi đè.
            for delay_ms in [0u64, 250, 500] {
                if delay_ms > 0 {
                    std::thread::sleep(Duration::from_millis(delay_ms));
                }
                let ok = unsafe {
                    let ex = GetWindowLongW(hwnd, GWL_EXSTYLE);
                    SetWindowLongW(hwnd, GWL_EXSTYLE, ex | WS_EX_LAYERED);
                    SetLayeredWindowAttributes(hwnd, 0, byte, LWA_ALPHA)
                };
                crate::log::line(&format!("window opacity {alpha} -> set ok={ok}"));
            }
        });
    }

    /// Gắn subclass chặn WM_CLOSE ngay khi HWND xuất hiện (cửa sổ được
    /// tạo trước app factory nên thường thấy ngay vòng đầu).
    fn install_close_subclass() {
        std::thread::spawn(|| {
            for _ in 0..500 {
                let hwnd = find_main_hwnd();
                if hwnd != 0 {
                    let mine = close_subclass_proc as usize as isize;
                    let prev = unsafe { SetWindowLongPtrW(hwnd, GWLP_WNDPROC, mine) };
                    ORIG_PROC.store(prev, std::sync::atomic::Ordering::SeqCst);
                    // Đọc lại để chứng minh proc của mình thật sự nằm
                    // trên cửa sổ (bài học v0.1.10–0.1.14: gắn mà
                    // không kiểm chứng thì hỏng cũng không biết).
                    let now = unsafe { GetWindowLongPtrW(hwnd, GWLP_WNDPROC) };
                    crate::log::line(&format!(
                        "close subclass install (longptr): hwnd={hwnd} prev={prev} verified={}",
                        (now == mine) as i32
                    ));
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            crate::log::line("close subclass install: window not found");
        });
    }

    /// Watcher chống chớp cửa sổ lúc khởi động ẩn (v0.1.9).
    /// Gốc rễ đã đọc từ source eframe 0.29.1: EpiIntegration::post_rendering
    /// gọi window.set_visible(true) VÔ ĐIỀU KIỆN sau frame đầu tiên — nó
    /// phớt lờ with_visible(false) của builder. Lệnh Visible(false) của
    /// app chỉ được áp SAU nhịp đó nên cửa sổ luôn lóe đúng 1 frame đã vẽ
    /// rồi mới ẩn (chủ phàn nàn ở v0.1.6, v0.1.8). Không sửa được từ phía
    /// egui, nên một thread riêng canh HWND trong ~6 giây đầu, thấy cửa sổ
    /// visible là SW_HIDE ngay (chu kỳ 5ms — thường kịp trước nhịp
    /// composite của DWM nên không frame nào kịp lên màn hình).
    pub fn spawn_startup_hide_watcher() {
        std::thread::spawn(|| {
            let start = std::time::Instant::now();
            let title: Vec<u16> = super::window_title().encode_utf16().chain(std::iter::once(0)).collect();
            let mut hidden_at: Option<std::time::Instant> = None;
            while start.elapsed() < Duration::from_secs(6) {
                let hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
                if hwnd != 0 {
                    let mut pid: u32 = 0;
                    let me = unsafe {
                        GetWindowThreadProcessId(hwnd, &mut pid);
                        GetCurrentProcessId()
                    };
                    if pid == me && unsafe { IsWindowVisible(hwnd) } != 0 {
                        unsafe { ShowWindow(hwnd, SW_HIDE) };
                        if hidden_at.is_none() {
                            crate::log::line(&format!(
                                "startup watcher: hid window after {}ms",
                                start.elapsed().as_millis()
                            ));
                        }
                        hidden_at = Some(std::time::Instant::now());
                    }
                }
                // Đã giấu được và yên 1.5s -> xong việc.
                if let Some(h) = hidden_at {
                    if h.elapsed() > Duration::from_millis(1500) {
                        break;
                    }
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            crate::log::line("startup watcher: done");
        });
    }

    /// Tìm HWND cửa sổ chính theo tiêu đề "NH Logs" + khớp PID tiến trình
    /// này (tránh đụng cửa sổ trùng tên của app khác), rồi hiện bằng
    /// ShowWindow. Trả về true nếu đã gọi được ShowWindow đúng cửa sổ.
    pub(super) fn win32_show_main_window() -> bool {
        let title: Vec<u16> = super::window_title().encode_utf16().chain(std::iter::once(0)).collect();
        let hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
        if hwnd == 0 {
            crate::log::line("win32 show: FindWindow(NH Logs) = 0");
            return false;
        }
        let mut pid: u32 = 0;
        let me = unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid);
            GetCurrentProcessId()
        };
        if pid != me {
            crate::log::line(&format!(
                "win32 show: hwnd pid {pid} != self {me} — bỏ qua"
            ));
            return false;
        }
        unsafe {
            // v0.1.7: chỉ SW_RESTORE khi cửa sổ đang thu nhỏ thật —
            // SW_RESTORE vô điều kiện trên cửa sổ ẩn khiến Windows dựng
            // lại placement một nhịp (nghi phạm chớp cửa sổ lần mở đầu).
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            } else {
                ShowWindow(hwnd, SW_SHOW);
            }
            BringWindowToTop(hwnd);
            SetForegroundWindow(hwnd);
        }
        crate::log::line(&format!("win32 show: ShowWindow OK hwnd={hwnd}"));
        true
    }

    /// Ẩn cửa sổ chính bằng ShowWindow(SW_HIDE) thô — đối xứng với
    /// win32_show_main_window, không qua cache cờ hiển thị của winit
    /// (xem ghi chú ở hide_main_window). Trả true nếu đã gọi được
    /// SW_HIDE đúng cửa sổ.
    pub(super) fn win32_hide_main_window() -> bool {
        let hwnd = find_main_hwnd();
        if hwnd == 0 {
            crate::log::line("win32 hide: window not found");
            return false;
        }
        unsafe { ShowWindow(hwnd, SW_HIDE) };
        crate::log::line(&format!("win32 hide: ShowWindow SW_HIDE hwnd={hwnd}"));
        true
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
        let show = MenuItem::with_id(super::ID_SHOW, "Mở NH Logs", true, None);
        let errors = MenuItem::with_id(super::ID_ERRORS, "Chỉ lỗi", true, None);
        let pause = MenuItem::with_id(super::ID_PAUSE, "Tạm dừng LIVE", true, None);
        let webui = MenuItem::with_id(super::ID_WEBUI, "Mở Web UI", true, None);
        let quit = MenuItem::with_id(super::ID_QUIT, "Thoát", true, None);
        let mini = MenuItem::with_id(super::ID_MINI, "Thu nhỏ / Mở rộng", true, None);
        let menu = Menu::new();
        menu.append_items(&[
            &show,
            &errors,
            &pause,
            &webui,
            &mini,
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
        match builder.build() {
            Ok(tray) => {
                crate::log::line("tray create OK");
                Some(TrayHandle { _tray: tray })
            }
            Err(e) => {
                crate::log::line(&format!("tray create FAIL: {e}"));
                None
            }
        }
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
        pub fn spawn_event_pump(
            &self,
            tx: Sender<TrayAction>,
            ctx_handle: CtxHandle,
            base_url: String,
        ) {
            crate::log::line("tray pump start");
            // v0.1.10: subclass chặn WM_CLOSE cần kênh báo về app + Context
            // để đánh thức — lưu vào static trước khi tx/ctx_handle bị
            // move vào thread pump, rồi cài subclass lên cửa sổ chính.
            if let Ok(mut slot) = CLOSE_TX.lock() {
                *slot = Some(tx.clone());
            }
            if let Ok(mut slot) = CLOSE_CTX.lock() {
                *slot = Some(ctx_handle.clone());
            }
            install_close_subclass();
            std::thread::spawn(move || {
                // v0.1.5 — pump TỰ THỰC THI các action không cần state của
                // app, NGAY trong thread pump, không chờ egui update():
                // bằng chứng log v0.1.4 cho thấy khi cửa sổ ẩn, update()
                // không chạy lại dù request_repaint/request_repaint_after
                // (eframe không lên frame cho viewport đang invisible) —
                // mọi action gửi qua kênh đều kẹt. Cụ thể:
                // - Quit: process::exit(0) tại chỗ.
                // - Show/OnlyErrors/double-click: gửi thẳng
                //   ViewportCommand (Visible/Minimized/Focus) qua Context
                //   (Context là Send+Sync, send_viewport_cmd an toàn từ
                //   thread khác) + vẫn chuyển action qua kênh để update()
                //   áp state khi cửa sổ hiện lại.
                // - OpenWebUi: mở trình duyệt tại chỗ (không chuyển kênh —
                //   tránh app mở lần hai khi update() chạy lại).
                // - TogglePause: chỉ chuyển kênh (cần state app; áp dụng
                //   khi cửa sổ hiện — không khẩn cấp lúc đang ẩn).
                let show_window = |src: &str| {
                    // Đường chính v0.1.6: Win32 ShowWindow thẳng ở mức OS.
                    let win32_ok = win32_show_main_window();
                    if let Ok(slot) = ctx_handle.lock() {
                        if let Some(ctx) = slot.as_ref() {
                            use eframe::egui::ViewportCommand;
                            // v0.1.7: Win32 đã hiện được thì KHÔNG gửi thêm
                            // lệnh Visible/Minimized của egui nữa — hai hệ
                            // cùng điều khiển hiển thị trong cùng một lần mở
                            // là nghi phạm chớp tắt lần mở đầu (egui áp
                            // trạng thái của nó muộn một nhịp so với OS).
                            // Chỉ còn Focus + repaint để đồng bộ state.
                            if !win32_ok {
                                ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                                ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                            }
                            ctx.send_viewport_cmd(ViewportCommand::Focus);
                            ctx.request_repaint();
                            crate::log::line(&format!(
                                "pump {src}: show done win32={win32_ok}"
                            ));
                            return;
                        }
                    }
                    crate::log::line(&format!("pump {src}: ctx not ready, channel only"));
                };
                loop {
                    match MenuEvent::receiver().recv_timeout(Duration::from_millis(200)) {
                        Ok(ev) => {
                            let id = ev.id().0.clone();
                            crate::log::line(&format!("pump menu event id={id}"));
                            match super::action_for_id(&id) {
                                Some(TrayAction::Quit) => {
                                    crate::log::line("pump quit -> process::exit(0)");
                                    std::process::exit(0);
                                }
                                Some(a @ (TrayAction::Show | TrayAction::OnlyErrors)) => {
                                    show_window("menu");
                                    if tx.send(a).is_err() {
                                        return;
                                    }
                                }
                                Some(TrayAction::OpenWebUi) => {
                                    match super::open_url(&base_url) {
                                        Ok(()) => crate::log::line("pump open web ui OK"),
                                        Err(e) => crate::log::line(&format!(
                                            "pump open web ui FAIL: {e}"
                                        )),
                                    }
                                }
                                Some(a) => {
                                    if tx.send(a).is_err() {
                                        return;
                                    }
                                    if let Ok(slot) = ctx_handle.lock() {
                                        if let Some(ctx) = slot.as_ref() {
                                            ctx.request_repaint();
                                        }
                                    }
                                }
                                None => {}
                            }
                        }
                        Err(_) => {} // timeout / disconnected: quay lại vòng lặp
                    }
                    while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
                        if let TrayIconEvent::DoubleClick { .. } = ev {
                            crate::log::line("pump tray double-click");
                            show_window("double-click");
                            if tx.send(TrayAction::Show).is_err() {
                                return;
                            }
                        }
                    }
                }
            });
        }
    }

    /// Đường dự phòng v0.1.4: app tự rút sự kiện tray NGAY trong update()
    /// mỗi frame. Receiver của tray-icon là kênh crossbeam dùng chung —
    /// thread pump và update() là hai consumer cạnh tranh, mỗi sự kiện
    /// chỉ tới đúng một nơi, không xử lý trùng. Nếu một đường chết (pump
    /// không nhận được sự kiện / update() ngủ khi ẩn), đường còn lại vẫn
    /// bắt được.
    pub fn poll_direct() -> Vec<TrayAction> {
        let mut out = Vec::new();
        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            let id = ev.id().0.clone();
            crate::log::line(&format!("poll menu event id={id}"));
            if let Some(a) = super::action_for_id(&id) {
                out.push(a);
            }
        }
        while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::DoubleClick { .. } = ev {
                crate::log::line("poll tray double-click");
                out.push(TrayAction::Show);
            }
        }
        out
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
        pub fn spawn_event_pump(
            &self,
            _tx: Sender<TrayAction>,
            _ctx_handle: CtxHandle,
            _base_url: String,
        ) {
        }
    }

    pub fn poll_direct() -> Vec<TrayAction> {
        Vec::new()
    }

    pub fn spawn_startup_hide_watcher() {}
}

pub use imp::{create, poll_direct, spawn_startup_hide_watcher, TrayHandle};
