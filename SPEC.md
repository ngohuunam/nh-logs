# SPEC — nh-logs

Đặc tả kỹ thuật của nh-logs, ứng dụng desktop native xem màn hình Logs
của NH Router. Tài liệu này mô tả hành vi của bản phát hành hiện tại
(**v0.1.20**) và là hợp đồng tham chiếu cho việc phát triển, kiểm chứng
và bảo trì. Lịch sử thay đổi theo phiên bản: [CHANGELOG.md](CHANGELOG.md).
Hướng dẫn cài đặt, build và vận hành: [README.md](README.md).

## 1. Phạm vi

nh-logs phục vụ một nhu cầu duy nhất: theo dõi và xử lý request lỗi của
NH Router trong vận hành hằng ngày, thay cho việc mở giao diện web trong
trình duyệt. Các màn hình cấu hình (Dashboard, Routing Studio, Providers,
Clients) nằm ngoài phạm vi và tiếp tục dùng giao diện web của NH Router.

Nguyên tắc bất biến:

- **Zero-Content:** ứng dụng không hiển thị nội dung prompt/response
  trong bất kỳ trường hợp nào, kể cả khi API trả về dữ liệu đó.
- **Chỉ đọc, trừ tags:** thao tác ghi duy nhất tới daemon là gắn/gỡ tag
  cho request. Ứng dụng không sửa cấu hình routing, không có cơ sở dữ
  liệu riêng, không lưu bản sao log.
- **Một file thực thi:** phát hành dạng một exe Windows x64, không cần
  cài đặt, chạy nền trong system tray.

## 2. Kiến trúc

```
┌─────────────┐   REST /api/logs/*  ┌──────────────────────────────┐
│  nh-logs    │ ──────────────────► │ NH Router daemon             │
│  (Rust)     │   POST /api/sse/    │ 127.0.0.1:8000 (mặc định)    │
│  egui/eframe│ ◄── ticket ──────── │                              │
│  glow       │   SSE  /api/events  │ /health                      │
└─────────────┘ ◄══════════════════ └──────────────────────────────┘
```

| Hạng mục | Lựa chọn | Ghi chú |
|---|---|---|
| Giao diện | eframe/egui 0.29, renderer glow | Không wgpu, không accesskit, không font mặc định của egui; tắt MSAA/depth/stencil |
| Bảng dữ liệu | Vẽ tay bằng painter | Header và mọi hàng dùng chung một mảng tọa độ cột; clip cứng theo từng ô; tooltip tự vẽ |
| Đồng thời | Thread nền std + kênh mpsc | Không dùng async runtime; mỗi tác vụ nền (tải dữ liệu, SSE, cập nhật, dịch) là một thread gửi kết quả về vòng lặp giao diện |
| HTTP | reqwest 0.12 blocking + rustls | Feature `json`, `socks` (đọc proxy hệ thống cho tính năng dịch) |
| Dữ liệu | serde / serde_json | Trường lạ từ API được bỏ qua, không gây lỗi |
| Tray | tray-icon (Windows) + thread pump riêng | Xem §7.2 |
| Toast | Viewport phụ của egui | Cửa sổ thật, always-on-top, không cướp focus; xem §7.1 |
| Font | Inter + GeistMono nhúng; fallback hệ thống cho CJK/JP/KR/các hệ chữ khác | Emoji màu không hỗ trợ (giới hạn thư viện vẽ chữ) |
| Cấu hình | JSON, xem §8 | |
| Đóng gói | `cargo build --release` | opt-z, LTO fat, codegen-units 1, panic abort, strip symbols; icon nhúng qua build script |

Ứng dụng vẽ lại theo sự kiện (dữ liệu mới, SSE, thao tác người dùng),
không polling giao diện. `unsafe` chỉ xuất hiện ở lớp FFI Win32 trực
tiếp trong module tray, nơi egui 0.29 không có API tương ứng; mỗi đường
code đó đều ghi log chẩn đoán.

## 3. Hợp đồng API với daemon

### 3.1 Xác thực và CSRF

- Khi daemon không đặt `NH_ADMIN_TOKEN`: chỉ chấp nhận kết nối loopback
  kèm kiểm tra CSRF same-origin. Ứng dụng không gửi các header
  `Authorization`, `x-api-key`, `x-goog-api-key`, `x-agent-id`,
  `x-agent-token` (daemon từ chối các header này ở chế độ trên).
- Mọi request POST/DELETE (xin SSE ticket, ghi/xóa tag) khai báo
  same-origin bằng header `Origin` đúng origin của base URL và
  `Sec-Fetch-Site: same-origin`. Thiếu khai báo này daemon trả
  `403 Same-origin CSRF failed`.
- Khi daemon đặt `NH_ADMIN_TOKEN`: cơ chế gửi token chưa được hỗ trợ.
  Ứng dụng hiện không gửi token trong bất kỳ trường hợp nào; trường
  `admin_token` trong file cấu hình chỉ giữ để tương thích ngược.

### 3.2 Endpoint sử dụng

| Endpoint | Mục đích | Ghi chú |
|---|---|---|
| `GET /health` | Trạng thái daemon | Phiên bản, routing version, catalog revision, số stream đang chạy |
| `GET /api/logs/requests`, `GET /api/logs/turns` | Bảng Request / Lượt | Phân trang phía server; lọc theo `q`, `outcome`, `leg_id`, `cache_status`, `request_type`, `client_id`, `tag`, `error_class`, `warning_code`, `trace_id`, `since_ts`; trả `{total, summary, items[]}` |
| `GET /api/logs/facets` | Số đếm cho chip kết quả | Summary của requests không chứa số đếm theo outcome |
| `GET /api/logs/requests/{request_id}` | Chi tiết request | Định danh bắt buộc là `request_id` dạng chuỗi; ID số của item trong danh sách không dùng được |
| `GET /api/logs/requests/{request_id}/diagnostics` | Wire trace và chẩn đoán | Sự kiện `NH_WIRE_TRACE` / `NH_WIRE_ANOMALY`; `wire_shape` có thể là object hoặc chuỗi JSON |
| `GET /api/logs/turns/{session_id}/{turn_id}/requests` | Request con của một lượt | Nạp từng đợt 10, tham số `offset`/`limit` |
| `GET /api/logs/tags` | Danh sách tag | |
| `POST`/`DELETE /api/logs/requests/{request_id}/tags[/{tag}]` | Gắn/gỡ tag | Tag tối đa 64 ký tự; thao tác ghi duy nhất của ứng dụng |
| `GET /api/logs/export` | Xuất dữ liệu | `format=csv\|jsonl\|json`, `view=requests\|turns`; lưu vào thư mục `exports` cạnh file cấu hình và hiển thị đường dẫn |
| `POST /api/sse/ticket`, `GET /api/events?ticket=…` | Kênh LIVE | Ticket dùng một lần, thời hạn 30 giây; thiếu ticket trả 401 |

Tham số triage: `has_failover=1`, `has_drift=1`, `has_warnings=1`,
`has_turn_limit=1`, `has_rc11_recovery=1`, `protocol_bridged=1`;
ẩn request client ngắt (499) bằng `exclude_disconnected=1`. Preset thời
gian 1H/24H/7N/30N/60N/Tất cả ánh xạ sang `since_ts`.

### 3.3 Kênh LIVE (SSE)

Bốn loại sự kiện: `connected`, `snapshot_reloaded`,
`routing_committed`, `request_logged`. Payload `request_logged` gồm
`id`, `request_id`, `session_id`, `turn_id`, `client_id`,
`outcome_category`, `status_code`, `cost_vnd`.

Hành vi client: mỗi lần kết nối dùng một thread đọc dòng riêng; watchdog
20 giây không có byte nào thì coi như mất kết nối; mọi byte, kể cả
keepalive dạng comment, đều tính là dấu hiệu sống; kết nối lại bằng
ticket mới với backoff 1/2/4/8 giây và không bỏ cuộc. Khi LIVE đang bật
mà SSE mất kết nối, ứng dụng poll dự phòng mỗi 10 giây.

## 4. Giao diện chính

- **Topbar:** trạng thái daemon và routing version, LIVE/Tạm dừng, nút
  Chỉ lỗi (bật/tắt hai chiều), Mở Web UI, Tải lại, Cấu hình, Thu nhỏ,
  Cập nhật. Tiêu đề cửa sổ chứa phiên bản: `NH Logs v<x.y.z>`.
- **Thanh lọc:** ô tìm kiếm, chip kết quả kèm số đếm (Tất cả / Thành
  công / Đã cứu / Lỗi cuối / Cổng chặn), preset thời gian, chip triage,
  bộ lọc nâng cao (Leg, Cache, Loại, Client, Lớp lỗi, Tag). Toàn bộ bộ
  lọc và trạng thái LIVE được khôi phục ở lần mở sau.
- **Bảng Requests:** hàng cao 25px, mỗi ô một dòng, thống nhất cỡ chữ
  12. Độ rộng cột cố định: Thời gian 130, Loại 104, Client 118, Model
  172, Giao thức 86, Tokens 292, Độ trễ 66, Chi phí 66, Tags 84; cột
  Đường đi/Nguồn lỗi co giãn, vùng badge 232px chỉ trừ vào vùng chữ khi
  hàng thực sự có badge. Chỉ hàng `final_error` nhuộm nền đỏ nhạt; hàng
  đã cứu giữ nền trắng; lỗi phía client dùng badge xám. Giới hạn phiên
  hiển thị dạng chip `sess <đã dùng>/<cho phép> (<tối đa>)`.
- **Số liệu:** Cache % = `cached ÷ input` (`input_tokens` đã bao gồm
  phần cached theo chuẩn hoá usage của router). Độ trễ hiển thị dạng
  rút gọn (`30s`, `34,5s`, `2,2m`).
- **Chế độ Lượt:** mỗi lượt một hàng, mở rộng tại chỗ; request con nạp
  từng đợt 10.
- **Phân trang:** phía server, 25/50/100 dòng mỗi trang. Chỉ báo tải
  lại nằm ở thanh phân trang cố định để bảng không xê dịch khi có bản
  ghi mới. Cuộn bảng không bị kéo về hàng đang chọn.
- **Phím tắt:** Ctrl+F tìm kiếm, F5/Ctrl+R tải lại, Space tạm
  dừng/tiếp tục LIVE, 1/2 chuyển chế độ, ↑/↓ chọn hàng, Esc đóng panel,
  Ctrl+E xuất CSV, F9 chế độ thu nhỏ.

## 5. Chi tiết request

Panel trượt phải rộng khoảng 640px gồm: badge loại/client/model/giao
thức, mã HTTP, badge nguồn lỗi (§6), tokens/cache, chi phí/độ trễ,
banner thông báo lỗi cuối, danh sách attempt (leg, provider, model,
giao thức nguồn→đích, key đã che, mã trạng thái, độ trễ, script action,
lý do cổng chặn, thông báo lỗi, lớp lỗi), kiểm tra Wire 4 chặng theo
nguyên tắc Zero-Content kèm anomaly và sự kiện chẩn đoán khác, quản lý
tag có hiệu lực ngay, sao chép request_id/lỗi đầy đủ/JSON chi tiết, và
nút Dịch dưới mỗi thông báo lỗi (§7.6).

Hành động "Mở leg trong Web UI" chỉ mở trang chủ giao diện web: giao
diện web hiện không hỗ trợ deep-link tới một leg cụ thể. Đây là giới
hạn đã biết và được ghi rõ trong giao diện cạnh nút bấm.

## 6. Badge nguồn lỗi

Thứ tự ưu tiên cho request (kiểm tra từ trên xuống): AND-Gate chặn →
Chưa gán dây → Client tắt → Client 4xx → Client ngắt (499) → SSRF chặn
→ Upstream Timeout → Đứt luồng SSE → Upstream 429 → Đã cứu →
`Upstream <mã trạng thái>` → không badge.

Thứ tự ưu tiên cho lượt: timeout → đứt luồng → SSRF → 429 → AND-Gate
chặn (n) → Chưa gán dây → Client tắt → Client 4xx → Client ngắt (499)
→ Upstream 5xx → Upstream 4xx → Lỗi upstream → Đã cứu (n).

## 7. Tính năng native

### 7.1 Toast lỗi cuối

Chỉ bắn cho `final_error` mới; từ 5 lỗi trong 30 giây gộp thành một
toast tổng; chống trùng theo `request_id`. Hai đường nạp: sự kiện SSE
`request_logged` và cơ chế diff trang 1 khi SSE mất kết nối (lần tải
đầu là mốc nền, không bắn toast). Toast là cửa sổ riêng always-on-top
neo góc phải-dưới màn hình chính, rộng 360px, cao tối đa 520px, không
cướp focus, tự hết hạn sau 10 giây. Viewport toast tồn tại thường trực
và hiện/ẩn bằng lệnh Visible để tránh chớp cửa sổ khi tạo mới. Bấm vào
thẻ toast mở cửa sổ chính kèm chi tiết request; bấm nút đóng chỉ tắt
toast. Có công tắc tắt trong Cấu hình, mặc định bật.

### 7.2 System tray và vòng đời cửa sổ (Windows)

- Nút đóng cửa sổ (X) thu ứng dụng xuống tray, không thoát. Thoát hẳn
  qua menu tray hoặc nút Thoát trong Cấu hình.
- Sự kiện tray do thread pump riêng thực thi trực tiếp (thoát tiến
  trình, hiện cửa sổ bằng Win32 `ShowWindow`/`SetForegroundWindow` với
  HWND khớp theo tiêu đề và PID, mở trình duyệt), vì khi cửa sổ ẩn,
  vòng lặp giao diện của egui không chạy để xử lý hàng đợi sự kiện.
- Ẩn cửa sổ cũng đi đường Win32 trực tiếp (`SW_HIDE`): trạng thái hiển
  thị mà winit lưu trong bộ nhớ đệm có thể lệch với trạng thái thật sau
  khi hiện cửa sổ bằng Win32, khiến lệnh ẩn qua egui trở thành no-op.
  Một window subclass chặn `WM_CLOSE` và `WM_SYSCOMMAND/SC_CLOSE` ở mức
  hệ điều hành; việc cài đặt được ghi log kèm cờ xác minh. Nếu tạo tray
  thất bại, subclass không được cài và đóng cửa sổ là thoát bình thường.
- Khởi động ẩn trong tray: cửa sổ được tạo ngoài vùng màn hình kèm một
  watcher dự phòng, và khôi phục hình học đã lưu khi mở từ tray. Cách
  này tránh hiện tượng chớp cửa sổ do eframe ép hiển thị sau frame đầu.
- Menu tray: Mở NH Logs, Chỉ lỗi, Thu nhỏ/Mở rộng, Tạm dừng LIVE, Mở
  Web UI, Thoát.

### 7.3 Chế độ thu nhỏ (mini)

Cửa sổ tắt trang trí, chỉ hiển thị 3 dòng log đầu tiên, cao 80px, nền
trong suốt 65% (Win32 layered window). Kéo trực tiếp trên dải để di
chuyển; mở rộng bằng double-click, phím F9 hoặc menu tray. Trạng thái
được ghi nhớ giữa các lần mở. Nhấp vào hàng trong chế độ này không mở
chi tiết.

### 7.4 Font và hệ chữ

Font nhúng Inter và GeistMono cho giao diện chính. Khi khởi động, ứng
dụng nạp font hệ thống làm fallback cho bốn nhóm chữ Hán, Nhật, Hàn và
các hệ chữ khác (Hy Lạp, Cyrillic, Do Thái, Ả Rập, Thái…), ghi log
nhóm nào nạp được font nào. Emoji màu không hiển thị được do giới hạn
của thư viện vẽ chữ.

### 7.5 Tự cập nhật

Ứng dụng kiểm tra phiên bản mới lặng lẽ khi khởi động và qua nút Cập
nhật trên topbar, bằng GitHub Releases API. Kho phát hành là private nên
cần một fine-grained personal access token chỉ-đọc, nhập một lần trong
Cấu hình và tự lưu khi nhập. Khi có bản mới, ứng dụng tải asset Windows
về file tạm cùng thư mục với file thực thi, đổi tên file đang chạy
thành hậu tố `.old.exe`, đưa bản mới vào đúng tên cũ, khởi động lại và
dọn file cũ ở lần mở kế tiếp.

### 7.6 Dịch thông báo lỗi

Nút Dịch nằm dưới banner lỗi cuối và dưới thông báo lỗi của từng
attempt; chỉ dịch khi người dùng bấm, bản dịch tiếng Việt hiển thị dưới
bản gốc, kết quả được cache theo nhà cung cấp, giao thức và nội dung.
Nhà cung cấp chọn trong Cấu hình và tự lưu khi thay đổi:

- **Google Translate** — endpoint dịch miễn phí, không cần API key.
- **Bing Translator** — luồng web của Bing Translator, không cần API key.
- **AI endpoint** — API tương thích OpenAI do người dùng cấu hình
  (URL, API key dạng Bearer, tên model), hỗ trợ cả giao thức Chat
  Completions (`/v1/chat/completions`) và Responses (`/v1/responses`).
  Prompt hệ thống yêu cầu chỉ trả bản dịch, giữ nguyên mã lỗi và
  request id.

Chỉ nội dung thông báo lỗi của provider được gửi đi khi bấm nút. Lỗi
dịch hiển thị gọn trong panel kèm nút Dịch lại. Endpoint của Google và
Bing là endpoint không chính thức; nếu bị thay đổi hoặc chặn, tính năng
báo lỗi rõ ràng thay vì treo.

## 8. Cấu hình và file dữ liệu

Thư mục cấu hình: `%APPDATA%\nh-logs\` trên Windows;
`$XDG_CONFIG_HOME/nh-logs/` hoặc `~/.config/nh-logs/` trên Linux.

- `config.json` — cấu hình dạng JSON. Thiếu file thì tạo mặc định;
  file hỏng không parse được thì dùng mặc định và giữ nguyên file lỗi.
  Nhóm trường chính: `base_url` (mặc định `http://127.0.0.1:8000`),
  `theme` (`auto`/`light`/`dark`), `page_size`, `toast_on_final_error`,
  `start_in_tray`, `view_mode`, `since_preset`, toàn bộ bộ lọc,
  `live_on`, hình học cửa sổ, `mini_mode`, token cập nhật, cấu hình
  dịch (nhà cung cấp, URL, key, model, giao thức). Trạng thái được ghi
  gộp tối đa một lần mỗi 2 giây khi thay đổi, và ghi nốt khi thoát.
- `nh-logs.log` — log chẩn đoán, ghi nối từng dòng không đệm. Chỉ ghi
  sự kiện vận hành (khởi động, tray, hiện/ẩn cửa sổ, toast, cập nhật,
  font fallback, lỗi dịch), không ghi nội dung log request. Chưa có cơ
  chế xoay vòng file log.
- `exports\` — file xuất CSV/JSONL/JSON.

## 9. Kiểm chứng và giới hạn đã biết

- Bộ test đơn vị: 67 test, chạy bằng `cargo test --release`. Self-test
  đầu-cuối với stub daemon: `nh-logs --self-test`. Code Windows được
  kiểm tra biên dịch chéo bằng target `x86_64-pc-windows-gnu`.
- Hợp đồng API ở §3 đã được kiểm chứng trực tiếp trên daemon thật:
  health, danh sách, facets, chi tiết/chẩn đoán theo `request_id`,
  lượt, vòng gắn/xóa tag, export, ticket và keepalive SSE.
- Giao diện được kiểm chứng bằng smoke test tự động kèm ảnh chụp cho
  từng đợt thay đổi (bảng, tooltip, cuộn, mini, toast, font đa hệ chữ,
  dịch).
- Các hành vi phụ thuộc thời gian thực của Windows/DWM (ẩn cửa sổ bằng
  nút X, toast không chớp, vòng tự cập nhật trọn vẹn, gọi thẳng dịch vụ
  dịch từ ứng dụng) cần xác nhận trên máy Windows thật; log chẩn đoán
  là nguồn đối chiếu đầu tiên khi có báo lỗi.
- Ngân sách bộ nhớ khi idle chưa được đo trên Windows thật; số đo trong
  môi trường render phần mềm không đại diện cho GPU thật.
- Chưa hỗ trợ: gửi token khi daemon đặt `NH_ADMIN_TOKEN`, deep-link
  tới leg trong giao diện web, hộp thoại chọn file khi export, xoay
  vòng file log, emoji màu.

## 10. Quyết định thiết kế

| # | Quyết định |
|---|---|
| D1 | Repo độc lập, ngoài repo NH Router |
| D2 | egui/eframe làm framework giao diện |
| D3 | Chi tiết request là panel trượt phải khoảng 640px |
| D4 | Chế độ Request giao trước, chế độ Lượt giao sau |
| D5 | Toast bật mặc định, chỉ cho `final_error`, có gộp chống spam |
| D6 | Nếu CSRF chặn ghi tag thì chấp nhận chỉ-đọc, không vòng qua backend (thực tế ghi được nhờ khai báo same-origin, §3.1) |
| D7 | Theme mặc định `auto` theo hệ điều hành |
| D8 | Cache % = `cached ÷ input` |
| D9 | Nút X thu xuống tray; thoát hẳn qua menu tray/Cấu hình |
| D10 | Dịch theo yêu cầu (bấm mới dịch), ba nhà cung cấp Google/Bing/AI |
| D11 | Tự cập nhật bằng token chỉ-đọc nhập trong Cấu hình; kho phát hành giữ private |
| D12 | Tài liệu gồm SPEC, README, CHANGELOG; mỗi bản phát hành kèm mục CHANGELOG trong cùng luồng |

## 11. Quy ước phát hành

Phiên bản chỉ tăng đúng một lần cho mỗi đợt phát hành, tại thời điểm
đẩy code; commit, push, tag và mục CHANGELOG đi trong một luồng. CI
build bản Windows theo tag `v*` và tạo GitHub Release kèm file thực
thi. Tài liệu được rà soát lại trong cùng phiên làm việc mỗi khi hành
vi hoặc stack thay đổi.
