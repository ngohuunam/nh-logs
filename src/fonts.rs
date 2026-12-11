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
//! Chữ Hán (thông báo lỗi provider TQ) dùng font CJK hệ thống nạp lúc
//! khởi động làm fallback — xem cuối hàm definitions().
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
    // Fallback đa ngôn ngữ (v0.1.19): thông báo lỗi từ provider nước
    // ngoài chứa chữ Hán/Nhật/Hàn và các hệ chữ khác — Inter/GeistMono
    // không có glyph nên egui vẽ "?" (chủ bắt lỗi 2026-12-11, rồi hỏi
    // tiếp chữ Nhật/Hàn/các ký tự khác). Không nhúng font vào binary
    // (mỗi font CJK 5–20 MB); nạp font hệ thống sẵn có trên máy làm
    // fallback cuối chuỗi, mỗi nhóm hệ chữ lấy font đầu tiên tìm thấy.
    // ab_glyph/epaint đọc .ttc qua FontData.index (mặt 0).
    // Trên Windows: SimHei/YaHei phủ Hán giản thể + kana + phần lớn
    // hangul thông dụng, Yu Gothic/Meiryo phủ Nhật đầy đủ, Malgun phủ
    // Hàn đầy đủ, Segoe UI phủ Hy Lạp/Cyrillic/Do Thái/Ả Rập/Thái...
    let fallback_groups: &[(&str, &[&str])] = &[
        (
            "CJK",
            &[
                r"C:\Windows\Fonts\simhei.ttf",
                r"C:\Windows\Fonts\msyh.ttc",
                r"C:\Windows\Fonts\Deng.ttf",
                r"C:\Windows\Fonts\simsun.ttc",
                r"C:\Windows\Fonts\msjh.ttc",
                "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
                "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
            ],
        ),
        (
            "JP",
            &[
                r"C:\Windows\Fonts\YuGothR.ttc",
                r"C:\Windows\Fonts\meiryo.ttc",
                r"C:\Windows\Fonts\msgothic.ttc",
            ],
        ),
        (
            "KR",
            &[
                r"C:\Windows\Fonts\malgun.ttf",
                r"C:\Windows\Fonts\gulim.ttc",
            ],
        ),
        (
            "Scripts",
            &[
                r"C:\Windows\Fonts\segoeui.ttf",
                "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            ],
        ),
    ];
    let mut proportional = vec!["Inter".to_owned()];
    let mut monospace = vec!["GeistMono".to_owned(), "Inter".to_owned()];
    for (name, candidates) in fallback_groups {
        let mut loaded: Option<&str> = None;
        for path in *candidates {
            if let Ok(bytes) = std::fs::read(path) {
                defs.font_data
                    .insert((*name).to_owned(), egui::FontData::from_owned(bytes));
                proportional.push((*name).to_owned());
                monospace.push((*name).to_owned());
                loaded = Some(path);
                break;
            }
        }
        match loaded {
            Some(path) => crate::log::line(&format!("fallback font {name}: {path}")),
            None => crate::log::line(&format!("fallback font {name}: none found")),
        }
    }
    defs.families.insert(egui::FontFamily::Proportional, proportional);
    defs.families.insert(egui::FontFamily::Monospace, monospace);
    defs
}
