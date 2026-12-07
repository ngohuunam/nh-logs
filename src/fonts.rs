//! Bộ font tối thiểu, nhúng tĩnh vào binary — thay toàn bộ font mặc định của
//! egui (Ubuntu-Light + Hack + Noto Emoji + emoji-icon ~ vài MB dữ liệu font và
//! atlas) bằng đúng 2 file:
//! - **Inter Regular** (OFL, `assets/Inter-Regular.ttf`): font chính của UI.
//!   Đây cũng chính là font UI-SPEC §1 quy định cho NH Router (Inter), phủ đầy
//!   đủ tiếng Việt — giao diện khớp thiết kế gốc hơn cả font mặc định của egui.
//! - **Geist Mono Regular** (OFL, `assets/GeistMono-Regular.ttf`): cột mono
//!   (model_id, mã kỹ thuật). Chuỗi mono trong app chủ yếu là ASCII; Inter đứng
//!   sau trong họ Monospace làm fallback glyph.
//!
//! Font nhúng nằm ở .rodata của binary (mmap, dùng chung, không vào heap);
//! egui chỉ raster hoá glyph thực dùng vào atlas theo nhu cầu.

use eframe::egui;

pub fn definitions() -> egui::FontDefinitions {
    let mut defs = egui::FontDefinitions::default();
    // Xoá sạch font bundled (nếu feature default_fonts có bật) — chỉ dùng 2 font trên.
    defs.font_data.clear();
    defs.families.clear();
    defs.font_data.insert(
        "Inter".to_owned(),
        egui::FontData::from_static(include_bytes!("../assets/Inter-Regular.ttf")),
    );
    defs.font_data.insert(
        "GeistMono".to_owned(),
        egui::FontData::from_static(include_bytes!("../assets/GeistMono-Regular.ttf")),
    );
    defs.families.insert(
        egui::FontFamily::Proportional,
        vec!["Inter".to_owned()],
    );
    defs.families.insert(
        egui::FontFamily::Monospace,
        vec!["GeistMono".to_owned(), "Inter".to_owned()],
    );
    defs
}
