//! Lịch sử thay đổi đi cùng binary, không cần file hoặc kết nối lúc chạy.
use eframe::egui::{self, Align, Align2, RichText};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const SOURCE: &str = include_str!("../CHANGELOG.md");

#[derive(Debug, PartialEq)]
enum Block {
    Title(String),
    Version(String),
    Section(String),
    Bullet(String),
    Paragraph(String),
}

// Giữ nhãn của link, bỏ đích. Không xoá dấu * đơn trong tên file *.exe.
fn plain(text: &str) -> String {
    let mut text = text.replace("**", "").replace('`', "");
    let mut from = 0;
    while let Some(start) = text[from..].find('[') {
        let start = from + start;
        let Some(mid) = text[start..].find("](") else {
            break;
        };
        let mid = start + mid;
        let Some(end) = text[mid..].find(')') else {
            break;
        };
        text.replace_range(mid..=mid + end, "");
        text.remove(start);
        from = mid - 1;
    }
    text
}

// Chỉ xử lý tập Markdown dùng trong CHANGELOG. Nối dòng xuống hàng
// trong cùng đoạn/gạch đầu dòng để UI tự ngắt theo chiều rộng thực tế.
fn parse(source: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut continuation = false;
    for line in source.lines().map(str::trim) {
        if line.is_empty() {
            continuation = false;
            continue;
        }
        let block = if let Some(title) = line.strip_prefix("# ") {
            Block::Title(plain(title))
        } else if let Some(title) = line.strip_prefix("## ") {
            Block::Version(plain(title))
        } else if let Some(title) = line.strip_prefix("### ") {
            Block::Section(plain(title))
        } else if let Some(item) = line.strip_prefix("- ") {
            Block::Bullet(plain(item))
        } else {
            if continuation {
                if let Some(Block::Bullet(text) | Block::Paragraph(text)) = blocks.last_mut() {
                    text.push(' ');
                    text.push_str(&plain(line));
                    continue;
                }
            }
            Block::Paragraph(plain(line))
        };
        continuation = matches!(block, Block::Bullet(_) | Block::Paragraph(_));
        blocks.push(block);
    }
    blocks
}

fn is_current(title: &str, version: &str) -> bool {
    title
        .split_whitespace()
        .next()
        .and_then(|s| s.strip_prefix('v'))
        == Some(version)
}

pub struct Changelog {
    blocks: Vec<Block>,
    scroll_pending: bool,
}

impl Changelog {
    pub fn on_start(seen: &str) -> Option<Self> {
        (seen != VERSION).then(Self::new)
    }

    pub fn new() -> Self {
        Self {
            blocks: parse(SOURCE),
            scroll_pending: true,
        }
    }

    /// Trả về false khi đóng bằng × hoặc Esc.
    pub fn show(&mut self, ctx: &egui::Context) -> bool {
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            return false;
        }
        let mut open = true;
        let size = (ctx.screen_rect().size() - egui::vec2(40.0, 80.0))
            .clamp(egui::vec2(180.0, 100.0), egui::vec2(700.0, 590.0));
        egui::Window::new(format!("Changelog — nh-logs v{VERSION}"))
            .open(&mut open)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .order(egui::Order::Foreground)
            .collapsible(false)
            .fixed_size(size)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .animated(false)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 7.0;
                        for block in &self.blocks {
                            match block {
                                Block::Title(title) => {
                                    ui.heading(title);
                                }
                                Block::Version(title) => {
                                    ui.add_space(7.0);
                                    let label = RichText::new(title).size(19.0).strong();
                                    if is_current(title, VERSION) {
                                        let header = egui::Frame::group(ui.style())
                                            .fill(ui.visuals().selection.bg_fill)
                                            .show(ui, |ui| {
                                                ui.set_min_width(ui.available_width());
                                                ui.label(
                                                    label
                                                        .color(ui.visuals().selection.stroke.color),
                                                );
                                            });
                                        if self.scroll_pending {
                                            header.response.scroll_to_me(Some(Align::Min));
                                        }
                                    } else {
                                        ui.separator();
                                        ui.label(label);
                                    }
                                }
                                Block::Section(title) => {
                                    ui.label(RichText::new(title).size(16.0).strong());
                                }
                                Block::Bullet(text) => {
                                    ui.horizontal_top(|ui| {
                                        ui.label("•");
                                        ui.add(
                                            egui::Label::new(RichText::new(text).size(14.0)).wrap(),
                                        );
                                    });
                                }
                                Block::Paragraph(text) => {
                                    ui.add(egui::Label::new(RichText::new(text).size(14.0)).wrap());
                                }
                            }
                        }
                        self.scroll_pending = false;
                    });
            });
        open
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_blocks_and_wrapped_lines() {
        assert_eq!(parse("# CHANGELOG\n## v1.2.3 — hôm nay\n### Thêm mới\n- **Dịch** `text`\n  ở đây\n- Mở\n\nXem [SPEC](SPEC.md)\nngay."), vec![
            Block::Title("CHANGELOG".into()),
            Block::Version("v1.2.3 — hôm nay".into()),
            Block::Section("Thêm mới".into()),
            Block::Bullet("Dịch text ở đây".into()),
            Block::Bullet("Mở".into()),
            Block::Paragraph("Xem SPEC ngay.".into()),
        ]);
    }

    #[test]
    fn exact_version_not_prefix_or_unreleased() {
        assert!(is_current("v0.1.2 — ngày", "0.1.2"));
        assert!(!is_current("v0.1.24 — ngày", "0.1.2"));
        assert!(!is_current("Chưa phát hành", "0.1.2"));
    }

    #[test]
    fn opens_for_old_config_or_new_version_only() {
        let cfg: crate::config::Config = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
        assert_eq!(cfg.theme, "dark");
        assert!(Changelog::on_start(&cfg.changelog_seen_version).is_some());
        assert!(Changelog::on_start("0.0.1").is_some());
        assert!(Changelog::on_start(VERSION).is_none());
    }
}
