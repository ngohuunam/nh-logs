<p align="center"><img src="assets/logo/nh-logs-logo.png" width="128" alt="nh-logs logo"></p>

# nh-logs

Ứng dụng desktop native xem màn hình Logs của NH Router, phục vụ theo
dõi và xử lý request lỗi trong vận hành hằng ngày mà không cần mở trình
duyệt. Một file thực thi Windows x64, chạy nền trong system tray: bảng
Requests/Lượt, chi tiết request kèm kiểm tra Wire 4 chặng, lọc và
triage, tags, export, cập nhật LIVE qua SSE, toast khi có lỗi cuối, chế
độ thu nhỏ 3 dòng, dịch thông báo lỗi ngoại ngữ và tự cập nhật.

Nguyên tắc cứng: **Zero-Content** — không hiển thị nội dung
prompt/response; thao tác ghi duy nhất tới daemon là gắn/gỡ tag; không
có cơ sở dữ liệu riêng.

Tài liệu liên quan: [SPEC.md](SPEC.md) (đặc tả kỹ thuật),
[CHANGELOG.md](CHANGELOG.md) (lịch sử phiên bản).

## Cài đặt và chạy (Windows)

Tải `nh-logs-v<x.y.z>-windows-x64.exe` từ trang Releases của kho phát
hành và chạy trực tiếp, không cần cài đặt. Mặc định ứng dụng kết nối
daemon NH Router tại `http://127.0.0.1:8000` trên cùng máy.

- Đóng cửa sổ (X) thu ứng dụng xuống system tray. Thoát hẳn qua menu
  tray hoặc nút Thoát trong Cấu hình.
- Tiêu đề cửa sổ chứa phiên bản đang chạy: `NH Logs v<x.y.z>`.
- **Tự cập nhật:** nút Cập nhật trên thanh công cụ. Kho phát hành là
  private, cần nhập một lần fine-grained personal access token chỉ-đọc
  (quyền Contents: Read-only, giới hạn ở kho phát hành) vào Cấu hình →
  "Token GitHub (cập nhật)"; token tự lưu khi nhập. Ứng dụng kiểm tra
  bản mới khi khởi động; bấm cập nhật sẽ tải, thay file thực thi và
  khởi động lại.
- **Dịch thông báo lỗi:** nút Dịch trong panel chi tiết, chỉ dịch khi
  bấm. Nhà cung cấp chọn ở Cấu hình → "Dịch thông báo lỗi": Google
  Translate, Bing Translator (không cần key) hoặc AI endpoint tương
  thích OpenAI (URL, API key, model; giao thức Chat Completions hoặc
  Responses).

## Cấu hình và dữ liệu

Thư mục `%APPDATA%\nh-logs\` trên Windows (`$XDG_CONFIG_HOME/nh-logs/`
hoặc `~/.config/nh-logs/` trên Linux) chứa:

- `config.json` — cấu hình dạng JSON, tạo mặc định ở lần chạy đầu.
  Ứng dụng ghi nhớ bộ lọc, trạng thái LIVE, chế độ xem, chế độ thu nhỏ,
  vị trí/kích thước cửa sổ, theme, khởi động ẩn trong tray, token cập
  nhật và cấu hình dịch.
- `nh-logs.log` — log chẩn đoán vận hành.
- `exports\` — file xuất CSV/JSONL/JSON.

## Build từ mã nguồn

Yêu cầu Rust stable. Windows là đích phát hành; Linux build được phục
vụ phát triển và kiểm thử (tray, độ trong suốt và subclass cửa sổ là
code riêng cho Windows).

```sh
cargo build --release                          # target/release/nh-logs[.exe]
cargo test --release                           # bộ test đơn vị
cargo check --target x86_64-pc-windows-gnu     # kiểm tra code Windows từ Linux
```

Stack: eframe/egui 0.29 (renderer glow), reqwest 0.12 blocking +
rustls, serde/serde_json, thread nền std + kênh mpsc. Bảng dữ liệu vẽ
tay bằng painter. Profile release tối ưu kích thước: opt-z, LTO fat,
codegen-units 1, panic abort, strip symbols.

## Kiểm thử không cần daemon thật

- Stub daemon: `python3 scripts/stub_server.py [port]` (mặc định
  18000). Điều khiển qua `POST /__control` với
  `{"sse_fail": bool, "inject_error": bool}`; biến môi trường
  `STUB_ITEMS=N` nhân số dòng dữ liệu.
- Self-test đầu-cuối:
  `NH_LOGS_BASE_URL=http://127.0.0.1:18000 ./target/release/nh-logs --self-test`
  — đạt khi dòng cuối là `SELF-TEST OK`.
- Ghi đè endpoint dịch Google khi kiểm thử: biến môi trường
  `NH_LOGS_TRANSLATE_URL`.

## Phát hành

CI build bản Windows theo tag `v*` và tạo GitHub Release kèm file thực
thi. Phiên bản tăng đúng một lần cho mỗi đợt phát hành tại thời điểm
đẩy code; commit, push, tag và mục CHANGELOG đi trong một luồng. SPEC,
README và CHANGELOG được cập nhật trong cùng phiên làm việc mỗi khi
hành vi hoặc stack thay đổi.
