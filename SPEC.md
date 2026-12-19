# SPEC — nh-logs

Đặc tả kỹ thuật của nh-logs, ứng dụng desktop native xem màn hình Logs
của NH Router. Tài liệu này mô tả hành vi của mã nguồn trong cây này
(**v0.1.30**) và là hợp đồng tham chiếu cho việc phát triển, kiểm chứng
và bảo trì. Lịch sử thay đổi theo phiên bản: [CHANGELOG.md](CHANGELOG.md).
Hướng dẫn cài đặt, build và vận hành: [README.md](README.md).

## 1. Phạm vi

nh-logs phục vụ một nhu cầu duy nhất: theo dõi và xử lý request lỗi của
NH Router trong vận hành hằng ngày, thay cho việc mở giao diện web trong
trình duyệt. Các màn hình cấu hình (Dashboard, Routing Studio, Providers,
Clients) nằm ngoài phạm vi và tiếp tục dùng giao diện web của NH Router.

Nguyên tắc bất biến:

- **Zero-Content** áp dụng cho cách trình bày Wire. Giao diện hiển thị
  thông báo lỗi do daemon trả về. Nút sao chép JSON lấy nguyên phản hồi
  chi tiết và export ghi dữ liệu từ daemon. Các đường này không tự lọc
  nội dung nhạy cảm. Dịch lỗi theo yêu cầu có thể gửi dữ liệu ra ngoài (§7.6).
- **Chỉ đọc, trừ tags** áp dụng cho dữ liệu nghiệp vụ trên daemon. Ứng
  dụng còn gửi POST xin ticket SSE, lưu cấu hình, log chẩn đoán và các
  bản xuất do người dùng yêu cầu (§8).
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

Ứng dụng vẽ lại theo sự kiện. `src/app.rs` cũng hẹn vẽ lại bằng
`request_repaint_after` để cập nhật trạng thái kết nối và các bộ đếm.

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
| `POST /api/sse/ticket`, `GET /api/events?ticket=…` | Kênh LIVE | POST gửi `{}`. GET gửi `Accept: text/event-stream`. Client xin ticket mới mỗi lần kết nối |

Theo `src/api.rs` và `src/app.rs`, REST có timeout 15 giây. Danh sách
truyền `page` và `page_size`. UI để trống `warning_code` và `trace_id`.
Facets và export bỏ phân trang. `facets_variant()` còn bỏ `outcome` và
các cờ triage và `client_id`: số trên chip luôn phản ánh mọi client
phù hợp với các bộ lọc nền khác. Export giữ bộ lọc khi chọn tối đa một
client; chọn nhiều thì báo giới hạn thay vì xuất sai dữ liệu.

Khi khởi động, ứng dụng chỉ lấy một trang Requests mới nhất (yêu cầu
200 hàng, không mốc thời gian hay bộ lọc) khi `known_clients` còn trống;
đã nhớ client thì không tải lại trang này (F6 giữ nguyên). Mỗi lần mở
dropdown Client, ứng dụng cũng discover một trang Requests không lọc
client (page 1, `page_size=200` như F6) ở thread nền, gộp ID và tên theo
`client_id` vào `known_clients`; tối đa một lần mỗi 60 giây và không
chặn giao diện. Ngay cạnh dropdown Client có nút icon làm mới (tooltip
“Cập nhật danh sách client”): bấm tay discover ngay, bỏ throttle 60 giây
(dùng lại đúng truy vấn discover trên, không gọi `/api/clients`), ghi mốc
mới cho throttle tự động; trong lúc chờ `Msg::Clients` nút bị disable và
đổi nhãn, lỗi discover hiện ngắn gọn dưới bộ lọc nâng cao (không nuốt im
lặng). Đường mở dropdown không áp điều kiện `known_clients`
trống. Mọi sự kiện SSE `request_logged` cũng ghi nhớ ngay client (id +
tên) vào `known_clients` kể cả khi tab đang lọc không khớp, nên client
mới phát request xuất hiện trong dropdown tức thì với 0 API thêm. Các
trang Requests và Lượt tiếp tục bổ sung danh sách. Không đọc danh sách
quản trị client (`/api/clients` không được gọi). Client chưa từng xuất
hiện qua SSE, discover, trang Requests hoặc bộ nhớ cấu hình có thể chưa
hiện trong menu.

Với nhiều ID, truy vấn song song theo từng `client_id` (tối đa 6 mỗi đợt).
Mỗi client lấy từ đầu đến `offset + limit` hoặc hết dữ liệu, chia trang
không quá 100 hàng. Sắp giảm dần theo `timestamp` (Requests) hoặc
`started_at` (Lượt), rồi cắt trang toàn cục. Cộng `total` và chi phí một
lần mỗi client; chi phí trung bình mỗi lượt tính theo số lượt. Cache =
100 × tổng cached / tổng input; thiếu số thô ở client có dữ liệu hoặc
mẫu số bằng 0 thì hiện `—`, không lấy trung bình các phần trăm.

Khi thêm tag, client cắt khoảng trắng hai đầu, từ chối chuỗi rỗng,
ký tự điều khiển hoặc chuỗi dài hơn 64 ký tự Unicode rồi POST JSON
`{"tag":"…"}` vào `/tags` của request. DELETE dùng `/tags/{tag}` với
tag mã hóa theo URL. Lỗi ghi được hiển thị trong giao diện.

Tham số triage: `has_failover=1`, `has_drift=1`, `has_warnings=1`,
`has_turn_limit=1`, `has_rc11_recovery=1`, `protocol_bridged=1`;
ẩn request client ngắt (499) bằng `exclude_disconnected=1`. Preset thời
gian 1H/24H/7N/30N/60N/Tất cả ánh xạ sang `since_ts`.

### 3.3 Kênh LIVE (SSE)

Bốn loại sự kiện: `connected`, `snapshot_reloaded`,
`routing_committed`, `request_logged`. Payload `request_logged` bản cũ
gồm `id`, `request_id`, `session_id`, `turn_id`, `client_id`,
`outcome_category`, `status_code`, `cost_vnd` (19 trường cùng
`trace_id`, `provider_id`, `leg_id`, `model_id`, `request_type`,
`src_proto`, `protocol`, `final_error_class`, `latency_ms`,
`warning_count`, `drift_count`, `config_version`). Daemon v0.8.25 gửi kèm bundle đầy đủ: các trường
phẳng trên cộng `schema_version`, `published_at`, `request` (dòng đầy
đủ cho bảng Requests, đúng hình dạng item list), `prompt` (dòng Lượt)
và `session` (dòng phiên). App parse đúng bundle này (`request` cho
Requests, `prompt` cho Lượt), không tự chế hình dạng phẳng; trường
phẳng chỉ bổ sung phần bundle thiếu khi chuẩn hoá trước mọi quyết
định. Thiếu bundle, app giữ đường cổng gộp 2 giây như trước.

`src/api.rs` đặt timeout kết nối SSE là 5 giây. `src/sse.rs` tính cả
keepalive vào hoạt động của luồng. Khi kết nối đang ở trạng thái
`Connected`, UI suy ra `Lost` nếu mốc hoạt động cuối đã quá 15 giây.
Watchdog của luồng đọc dùng ngưỡng im lặng 20 giây. Mỗi lần nối lại
xin ticket mới, chờ lần lượt 1, 2, 4 rồi 8 giây giữa các lần lỗi và
lặp ở mức 8 giây đến khi có lệnh dừng.

Với `request_logged`, app ghi client (`client_id` + `client_label` vào
`known_clients`) ngay khi xử lý sự kiện, trước mọi xét tab/lọc, để
dropdown Client có client mới mà không cần thêm API. Tab đang mở chỉ tự
tải lại khi LIVE bật, không
tạm dừng, ở trang 1 và ô tìm kiếm trống. Khi LIVE bật nhưng thiếu một
trong các điều kiện còn lại, chỉ tăng pill “dòng mới”. LIVE tắt thì
không tăng pill. Các yêu cầu tự tải đến trong khi đang tải được gộp
thành một lần tải bù, không chặn hiển thị kết quả vừa về. Quy tắc này
độc lập với việc làm mới tab nền (§4).

Chèn dòng trực tiếp từ payload (sseins): khi payload gửi đủ trường vẽ
dòng (bundle `request`/`prompt` của daemon v0.8.25, hoặc trường phẳng
`timestamp` hữu hạn dương kèm ít nhất một trường token hiện diện;
token bằng 0 thật vẫn đủ) và sự kiện chắc chắn khớp bộ lọc của tab
đang mở — outcome (gồm alias "200"/"gate_blocked_only"), tập client,
leg (khớp `leg_id` hoặc một đoạn của `path_summary` ở bảng Requests;
bảng Lượt không suy được leg từ `prompt` nên có lọc leg thì không
chèn), loại request; giao thức không có bộ lọc tab riêng nên mặc định
qua; lớp lỗi, cache, tag và các cờ triage suy được từ payload — app
dựng dòng ngay trong bộ nhớ (`LogRequestItem` cho Requests,
`LogTurnItem` cho Lượt), chèn vào đầu trang 1, cắt đuôi theo số dòng
mỗi trang, tăng tổng số thêm một và KHÔNG gọi API. Chống trùng theo
`request_id` (Requests) hoặc `(session_id, turn_id)` (Lượt). Chèn chỉ
xảy ra khi LIVE bật, không tạm dừng, ở trang 1, ô tìm trống và không
đang tải dở (đang tải dở thì giữ đường tải bù qua cổng như cũ). Tab
nền đã nạp trang 1 cũng chèn tương tự nếu khớp và giữ nguyên
badge/dirty cho sự kiện không chèn được. Dòng chèn không đụng hàng
đang chọn hai chế độ (Dính hàng tự theo `request_id` ở vòng vẽ; Cố
định vị trí giữ nguyên số thứ tự) và không đổi panel đang mở. Payload
thiếu bundle/trường vẽ dòng hoặc không khớp chắc chắn thì giữ nguyên
đường cổng gộp 2 giây bên dưới làm phương án dự phòng — không hồi quy
bão truy vấn, không đối chiếu định kỳ. Khi SSE nối lại thành công sau
một đợt mất kết nối, app đối chiếu API đúng một lần cho tab đang mở
qua cùng cổng gộp; lần nối đầu tiên không đối chiếu.

Tải lại tự động của tab đang mở đi qua một cổng gộp (throttle-a):
sự kiện `request_logged` và lượt poll dự phòng chỉ đánh dấu cần tải lại;
lần tải thật diễn ra tối đa một lần mỗi 2 giây và không chồng lên lần tải
chưa xong — xong mà còn dấu cần tải thì tải tiếp một lần. Dấu cần tải gồm
cả dirty tích lũy trong khi đang tải kể cả khi dirty đặt ở đường không qua
`note_auto_event` (throttle-b hợp nhất dirty vào dấu cần tải khi tải xong
không lỗi, vẫn qua cổng 2 giây); tải lỗi giữ dirty và không tự tải bù khi
thiếu sự kiện mới. Facets đi kèm
đúng lần tải đã gộp. Health không gọi theo mỗi lần tải tự động (chỉ tải
tay và lần tải đầu khi khởi động). Thao tác tay (Tải lại, đổi lọc/trang,
đổi tab, phím tắt) vẫn tải ngay, không bị cổng 2 giây chặn; thế hệ tải
mới nhất vẫn thắng. Tổng số lần tải bảng tự động/nền đồng thời toàn ứng
dụng tối đa 2; quá trần thì chỉ Auto/Background xếp hàng gộp theo tab,
lần mới nhất thắng. Tải tay (phân trang, đổi cỡ trang, Tải lại, đổi
lọc/tab) không bao giờ bị trần đồng thời đưa vào hàng đợi: luôn bắn
ngay, bỏ yêu cầu cũ cùng tab còn xếp hàng để lần tay mới nhất thắng
(pagefix-a).

`should_fallback_poll` và vòng cập nhật trong `src/app.rs` chỉ cho phép
tải dự phòng khi LIVE bật, không tạm dừng, trạng thái khác `Connected`,
đang ở trang 1, panel chi tiết đóng và ô tìm kiếm trống. Hai lần poll
cách nhau ít nhất 10 giây; lượt poll đủ điều kiện được đánh dấu cần tải
và đi qua cùng cổng gộp tự động ở trên thay vì tải chồng khi đang tải dở. Tạm dừng chặn việc tự làm mới
bảng. Toast SSE vẫn có thể xuất hiện nếu LIVE và thông báo còn bật.

Reconnect đối chiếu một lần: khi SSE đã từng sống, rớt xuống
Reconnecting/Lost rồi nối lại thành công (byte hoạt động, sự kiện đầu
hoặc trạng thái Connected), app đối chiếu API đúng một lần cho tab
đang mở qua cùng cổng gộp 2 giây (chỉ khi LIVE bật, không tạm dừng, ở
trang 1 và ô tìm trống). Không đối chiếu định kỳ; nối đầu tiên lúc
khởi động và các byte tiếp theo khi đang sống không sinh đối chiếu.
Poll dự phòng 10 giây khi đang mất kết nối giữ nguyên như trên.
Đo tách nguồn trên GUI thật với stub ghi log từng GET (sseins-b): burst bundle đầy đủ khớp lọc trong cửa sổ sạch (đã xong tải đầu, đang nối, không reconnect, không poll) cho 0 GET `/api/logs` phát sinh; các GET còn lại quanh reconnect tách được thành đúng một tải poll dự phòng lúc rớt stream cộng đúng một lần tải đối chiếu sau khi nối lại — ngoài cửa sổ burst sạch, không phải tải theo sự kiện.

## 4. Giao diện chính

- **Topbar:** trạng thái daemon và routing version, LIVE/Tạm dừng, nút
  Chỉ lỗi (bật/tắt hai chiều), Mở Web UI, Tải lại, Cấu hình, Changelog,
  Thu nhỏ, Cập nhật. Tiêu đề cửa sổ chứa phiên bản: `NH Logs v<x.y.z>`.
- **Tab:** thanh tab dưới topbar; mỗi tab là một không gian xem độc
  lập gồm chế độ Request/Lượt, toàn bộ bộ lọc, trang, hàng đang chọn
  và panel chi tiết đang mở. Tên tab tự sinh từ bộ lọc (chế độ, kết
  quả, client, leg, chuỗi tìm kiếm, khoảng thời gian), bấm đúp để đặt
  tên riêng. Nút + mở tab mới sao chép bộ lọc của tab hiện tại; đóng
  tab cuối tự mở một tab mặc định. Tab nền khớp lỗi cuối mới nhận số
  đếm lỗi chưa xem; LIVE và toast vẫn toàn cục.
  - Khi LIVE đang chạy, `request_logged` đánh dấu tab nền có dữ liệu
    cũ (`dirty`) nếu kết quả và tập Client có thể khớp. Thiếu thông tin
    thì ưu tiên làm mới; máy chủ vẫn áp dụng đầy đủ bộ lọc khi tải.
    Ngoại lệ chèn dòng (sseins): payload đủ vẽ dòng, tab nền đã tải
    trang 1 và sự kiện chắc chắn khớp bộ lọc thì dòng được chèn thẳng
    vào đầu trang đó (cắt đuôi theo số dòng/trang, tổng +1) và không
    đặt `dirty` thêm cho sự kiện đã chèn; số lỗi chưa xem vẫn đếm như
    cũ. Tab chưa tải trang 1, không khớp hoặc payload thiếu giữ nguyên
    luật dirty/badge và tải nền bên dưới.
  - Mỗi sự kiện xét tải các tab nền `dirty` chưa bận, tối đa một lần
    mỗi 10 giây cho từng tab. Tải nền không đổi tab đang xem, không xoá
    số đỏ. Sự kiện đến trong lúc tải vẫn đánh dấu dữ liệu cũ.
  - Mở tab xoá số đỏ. Nếu còn `dirty` và LIVE đang chạy, tải ngay,
    không chờ giới hạn nền; giữ bộ lọc, trang, panel và lượt mở rộng.
    Cờ được lấy khi bắt đầu tải và khôi phục nếu thất bại.
  - Khi tắt LIVE hoặc tạm dừng, không đánh dấu hay tự tải thêm. Khi
    chạy lại, xét ngay các cờ còn giữ theo quy tắc trên. Cờ và mốc
    thời gian chỉ tồn tại trong phiên.
- **Thanh lọc:** ô tìm kiếm, chip kết quả kèm số đếm (Tất cả / Thành
  công / Đã cứu / Lỗi cuối / Cổng chặn), preset thời gian, chip triage,
  bộ lọc nâng cao (Leg, Cache, Loại, Client, Lớp lỗi, Tag). Lọc Client
  có nút tóm tắt, menu checkbox rộng 364px, tên dài rút gọn theo pixel
  kèm tooltip; nút icon refresh ngay cạnh dropdown (tooltip “Cập nhật
  danh sách client”, bấm tay bỏ throttle 60 giây, disable + đổi nhãn khi
  đang tải, lỗi hiện ngắn gọn dưới bộ lọc nâng cao). Ô tìm theo chuỗi con không phân biệt hoa thường và hai
  nút chọn/bỏ tất cả kết quả khớp nằm trên danh sách cuộn. Bỏ hết =
  “Tất cả” (không lọc). Mỗi tab lưu `client_ids`, đọc được `client_id`
  đơn cũ. Tên tự sinh ghi tối đa hai tên và số còn lại. Badge lỗi nền
  chỉ đếm client trong tập đã chọn hoặc mọi client khi tập rỗng.
- **Bảng Requests:** hàng cao 25px, mỗi ô một dòng, thống nhất cỡ chữ
  12. Cột mặc định: Thời gian 130, Loại 104, Client 118, Session 130,
  Model 150, Giao thức 86, Đường đi/Nguồn lỗi co giãn (tối thiểu 150),
  Turn (ẩn), Tokens/Cache 260, Độ trễ 66, Chi phí 66, Tags 84. Giữ
  hiện/ẩn và độ rộng đã kéo theo ID cột. Chữ đường đi rút gọn kèm tooltip.
  Vùng badge tối đa 184px, co theo chiều rộng cột và chỉ trừ vào
  vùng chữ khi hàng thực sự có badge. Chỉ hàng `final_error` nhuộm nền đỏ nhạt; hàng
  đã cứu giữ nền trắng; lỗi phía client dùng badge xám. Giới hạn phiên
  hiển thị dạng chip `sess <đã dùng>/<cho phép> (<tối đa>)`.
- **Hiệu năng render (F1/F2a, perffix-a; sửa kế accounting chiều cao,
  perffix-b):** mỗi frame chỉ các hàng giao vùng nhìn thấy của vùng cuộn
  (cộng đệm 2 hàng mỗi phía) mới được định dạng chữ/vẽ/tương tác; hàng
  ngoài khoảng được thay bằng khoảng trống cùng chiều cao. Chiều cao
  cuộn tổng được cấp phát đúng một lần: header + spacer trên + các hàng
  được vẽ (bảng Requests cấp phát đúng một nhịp/hàng) + spacer dưới —
  không còn khối tổng cấp phát chồng lên spacer, nên cuộn tới cuối
  không còn vùng trống thừa và cuộn giữa không có khoảng trống. Hàm
  thuần `visible_rows_before` tính khoảng vẽ; `table_scroll_height` và
  `windowed_scroll_parts` chốt kế toán chiều cao (test biên riêng).
  Ở bảng Lượt, chiều cao hàng mở rộng đo ở frame trước chỉ được cập nhật
  bởi chính hàng mở rộng (`next_expanded_height`); hàng thường vẽ sau
  không ghi đè về nhịp thường, nên hàng ngay sau hàng mở rộng vẫn nằm
  trong khoảng vẽ khi đang nhìn thấy. Phím ↑/↓ vẫn cuộn tới hàng được
  chọn (hàng chọn luôn nằm trong khoảng vẽ ở frame reveal). Tooltip
  của ô chỉ được dựng chuỗi khi con trỏ thật sự nằm trên ô đó (trước
  đây chuỗi được sao chép/dựng vô điều kiện cho mọi hàng mỗi frame);
  nội dung tooltip không đổi. Mini mode giữ nguyên (tối đa 3 hàng,
  không header). Riêng bảng Requests, closure cuộn ép
  `item_spacing.y = 0` (perffix-c): spacing y toàn cục của app là 6px
  sẽ cộng phantom sau mỗi allocate nên cursor đi nhanh hơn tọa độ
  sơn thật của hàng, tổng nội dung phình và cuối bảng thừa vùng trống
  dù spacer + hàng vẽ đã đúng một lần pitch — hàm thuần
  `scroll_cursor_end` chốt điểm cuối cursor khớp `table_scroll_height`
  ở mọi cửa sổ vẽ khi spacing_y = 0 (trước sửa, cửa sổ cuối
  78..100 phình +144px ≈ 5,5 nhịp).
  Đường chèn dòng từ SSE (F3, perffix-d) dựng row tối đa một lần mỗi
  sự kiện/tab đủ điều kiện: kiểm-tra-rồi-chèn gộp một chỗ và row đã
  dựng được mang thẳng sang bước chèn; các gate rẻ (trang/chế độ,
  trùng id theo tham chiếu chuỗi, predicate filter-khớp chỉ từ payload
  phẳng) chạy trước khi dựng row ở cả đường tab đang mở lẫn tab nền,
  trong khi bản đầy đủ trên row đã dựng vẫn là quyết định cuối —
  tập điều kiện chèn và khớp filter giữ nguyên. `normalize_with_bundle`
  không còn deep-clone bundle, `effective_outcome`/`effective_client_id`
  trả `Cow<str>` mượn chuỗi sẵn có. Số đếm chip từ facets được cache
  theo chữ ký của `facets_variant()` cộng TTL ngắn `FACETS_TTL` = 20
  giây: chỉ tải tay, chữ ký đổi, chưa có facets, hoặc quá TTL mới
  gọi GET facets; tải tự động/nền cùng chữ ký trong TTL giữ số đếm
  đang hiển thị (số đếm có thể cũ tối đa 20 giây). Chữ ký gồm đúng
  các lọc nền mà facets giữ (`q`/khoảng/`leg`/tag/lớp lỗi...) và
  không gồm `client`/`outcome`/cờ triage/phân trang (mốc khoảng
  dùng preset ổn định thay cho `since_ts` trôi từng giây). Lỗi
  facets giữ số cũ và không cập nhật mốc thành công; facets của
  chữ ký cũ không ghi đè chữ ký mới. Nhịp repaint nền (F5,
  perffix-f): không còn hẹn frame cứng 400ms khi ẩn / 500ms khi có
  toast / 5s khi LIVE rảnh — mỗi frame chỉ hẹn đúng mốc kế tiếp sớm
  nhất tính từ state (toast hết hạn, mốc Lost sau 15s im lặng byte,
  poll dự phòng 10s khi gate đủ điều kiện, cổng tải tự động 2s; trần
  500ms chỉ áp khi chưa có mốc nào mà còn tải/hàng đợi — đã có mốc thì
  mốc luôn thắng trần kể cả mốc xa hơn 500ms — không mốc nào thì
  không hẹn và thread nền tự đánh thức khi có kết quả). Cửa sổ ẩn
  xuống tray và không có toast thì đi đường tắt: vẫn rút tray
  action, xử lý kết quả nền, poll dự phòng và tooltip, nhưng không
  vẽ viewport toast rỗng; khi cửa sổ hiện, viewport toast vẫn thường
  trực như trước (tránh cửa sổ to giữa màn hình trên Windows).
  Giao diện và hành vi nhìn thấy (toast hiện/hết hạn, menu/tooltip
  tray, mốc Lost, nhịp dịch/kiểm tra cập nhật) không đổi (xem
  M1-REPORT §49).
- **Chọn hàng trong bảng Requests.** Bấm một hàng để mở chi tiết hoặc
  dùng ↑/↓ để di chuyển vùng chọn. Mỗi tab nhớ hàng được chọn riêng.
  Hai nút trên thanh phân trang đổi chế độ ngay, không tải lại bảng.
  - **Dính hàng** (mặc định) giữ dải màu đậm theo `request_id` khi LIVE
    thêm bản ghi hoặc khi tải lại. Nếu hàng nằm ngoài trang đang xem,
    dải màu ẩn cho đến khi người dùng mở trang chứa hàng đó.
  - **Cố định vị trí** giữ số thứ tự hàng trên trang. Khi dữ liệu thay
    đổi, hàng ở vị trí đó được chọn và panel đang mở hiển thị chi tiết
    của hàng mới. Nếu trang có ít hàng hơn vị trí đã chọn, dải màu ẩn
    và vị trí được giữ cho trang có đủ hàng. Panel đã đóng vẫn đóng.
- **Số liệu:** Cache % = `cached ÷ input` (`input_tokens` đã bao gồm
  phần cached theo chuẩn hoá usage của router). Độ trễ hiển thị dạng
  rút gọn (`30s`, `34,5s`, `2,2m`).
- **Chế độ Lượt:** mỗi lượt một hàng vẽ tay trên lưới cột cố định như
  bảng Requests (nút mở/thu gọn, Thời gian, Client, Turn/Session co
  giãn, Request, Loại, Giao thức, Tokens/Cache, Chi phí, Độ trễ, Nguồn
  lỗi, Tags; cột Session/Turn riêng mặc định ẩn), mở rộng tại chỗ bằng
  cách bấm cả hàng hoặc nút Mở rộng; request con nạp từng đợt 10, bấm
  cả hàng request con mở panel chi tiết.
- **Hiện/ẩn và độ rộng cột:** nút Cột ở hàng lọc mở menu đánh dấu
  hiện/ẩn từng cột, nhớ riêng cho Request và Lượt. Kéo mép phải tiêu
  đề cột để tăng/giảm độ rộng (kẹp 40–700px), bấm đúp mép về mặc
  định; độ rộng được nhớ. Cột co giãn hấp thụ phần thừa trừ khi đã
  được kéo thành độ rộng cố định, khi đó bảng cuộn ngang lúc tràn.
- **Phân trang:** phía server, 25/50/100 dòng mỗi trang; mặc định
  25 dòng/trang (page25-a). Config cũ ghi sẵn 50 mà người dùng chưa
  từng tự chọn ở UI (cờ `page_size_chosen` còn false) được migrate
  một lần sang 25 khi nạp và lưu lại; giá trị khác 50 hoặc 50 đã chọn
  tay giữ nguyên. Chỉ báo tải
  lại nằm ở thanh phân trang cố định để bảng không xê dịch khi có bản
  ghi mới. Cuộn bảng không bị kéo về hàng đang chọn. Bấm Trang
  sau/trang trước hoặc đổi 25/50/100 dòng/trang là tải tay, luôn gửi
  request ngay kể cả khi Auto/Background đang chạy đủ trần 2
  (pagefix-a).
- **Phím tắt:** Ctrl+F tìm kiếm, F5/Ctrl+R tải lại, Space tạm
  dừng/tiếp tục LIVE, 1/2 chuyển chế độ, ↑/↓ chọn hàng, Esc đóng panel,
  Ctrl+E xuất CSV, F9 chế độ thu nhỏ, Ctrl+T tab mới, Ctrl+W đóng
  tab, Ctrl+Tab chuyển tab kế.

## 5. Chi tiết request

Panel chi tiết dính phải, liền với bảng theo chiều ngang: mở panel
thì bảng thu nhỏ, đóng panel bảng bung hết chiều ngang. Độ rộng mặc
định 460px, kéo vách ngăn để đổi tỉ lệ (kẹp 380–1000px), độ rộng
được nhớ; panel cuộn riêng. Nội dung gồm: badge loại/client/model/giao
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

Khi LIVE và thông báo cùng bật, ứng dụng nhận `final_error` từ SSE và
so sánh các lần tải trang 1 của Requests theo `request_id`. Lần đầu
lập mốc nền. Chỉ so sánh khi `suppress_diff_toast` tắt, kể cả lúc SSE
đang nối. `src/toast.rs` phát từng thẻ cho bốn lỗi đầu trong cửa sổ
30 giây, phát tổng ở lỗi thứ năm và hạn chế các thẻ tiếp theo.

Toast là cửa sổ riêng always-on-top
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
Cấu hình và tự lưu khi nhập. Khi người dùng bấm nút xác nhận bản mới, ứng dụng tải asset có hậu tố `windows-x64.exe`
về file tạm cùng thư mục với file thực thi, đổi tên file đang chạy
thành hậu tố `.old.exe`, đưa bản mới vào đúng tên cũ, khởi động lại và
dọn file cũ ở lần mở kế tiếp.

### 7.6 Dịch thông báo lỗi

Nút Dịch nằm dưới banner lỗi cuối và dưới thông báo lỗi của từng
attempt; chỉ dịch khi người dùng bấm, bản dịch tiếng Việt hiển thị dưới
bản gốc, kết quả được cache theo nhà cung cấp, giao thức và nội dung.
Cache nằm trong bộ nhớ. Khóa không gồm URL hoặc model AI. Khi khởi tạo
lượt dịch mới, ứng dụng xóa cache nếu đã có hơn 200 mục. `src/translate.rs`
đặt timeout 30 giây cho mỗi yêu cầu HTTP. Cấu hình được tự lưu khi đổi.

- **Google Translate** — endpoint dịch miễn phí, không cần API key.
- **Bing Translator** — luồng web của Bing Translator, không cần API key.
- **AI endpoint** — API tương thích OpenAI do người dùng cấu hình
  (URL đầy đủ và model bắt buộc, Bearer key tùy chọn), hỗ trợ cả giao thức Chat
  Completions (`/v1/chat/completions`) và Responses (`/v1/responses`).
  Client POST trực tiếp vào URL đã nhập, không tự nối đường dẫn.
  `chat` gửi `messages`, `responses` gửi `instructions` và `input`.
  Prompt hệ thống yêu cầu chỉ trả bản dịch, giữ nguyên mã lỗi và
  request id.

Khi bấm Dịch, thông báo lỗi được gửi nguyên văn cho dịch vụ đã chọn.
Google nhận văn bản trong tham số URL `q`. Lỗi
dịch hiển thị gọn trong panel kèm nút Dịch lại. Endpoint của Google và
Bing là endpoint không chính thức; nếu bị thay đổi hoặc chặn, tính năng
báo lỗi rõ ràng thay vì treo.

### 7.7 Changelog trong ứng dụng

Nút **Changelog** mở cửa sổ ở giữa ứng dụng, không đổi tab hoặc panel
chi tiết. Nội dung lấy từ `CHANGELOG.md` nhúng lúc biên dịch, không cần
file bên ngoài hay kết nối mạng. Mỗi lần mở, cửa sổ cuộn tới tiêu đề
phiên bản đang chạy và tô nền tiêu đề đó. Cuộn lên hoặc xuống để đọc
các mục khác. Đóng bằng × hoặc Esc.

Khi khởi động, nếu `changelog_seen_version` khác phiên bản đang chạy,
ứng dụng tự mở Changelog. Cài mới và cấu hình cũ thiếu trường này
được xem như chưa đọc. Nếu khởi động dưới khay hoặc ở chế độ thu nhỏ,
cửa sổ hiện khi trở lại giao diện đầy đủ. Chỉ khi đóng Changelog mới
ghi phiên bản đã xem vào `config.json`; lần khởi động kế tiếp của cùng
phiên bản không tự mở lại.

## 8. Cấu hình và file dữ liệu

Thư mục cấu hình: `%APPDATA%\nh-logs\` trên Windows;
`$XDG_CONFIG_HOME/nh-logs/` hoặc `~/.config/nh-logs/` trên Linux.

- `config.json` — cấu hình dạng JSON. Thiếu file thì tạo mặc định;
  nếu JSON hỏng thì nạp mặc định. Lần lưu sau có thể ghi đè file hỏng.
  Nhóm trường chính: `base_url` (mặc định `http://127.0.0.1:8000`),
  `theme` (`auto`/`light`/`dark`), `page_size`, `toast_on_final_error`,
  `start_in_tray`, `tabs` + `active_tab` (toàn bộ trạng thái từng tab:
  chế độ, bộ lọc gồm chuỗi tìm kiếm, trang, panel chi tiết đang mở,
  lượt đang mở rộng), `detail_width`, `req_cols`/`turn_cols` (hiện/ẩn
  và độ rộng cột), `known_clients`, `live_on`, hình học cửa sổ,
  `mini_mode`, `changelog_seen_version` (mặc định rỗng), token cập nhật, cấu hình
  dịch (nhà cung cấp, URL, key, model, giao thức). `src/config.rs` đặt mặc định 25 dòng/trang,
  `requests`, `1h`, `auto`, LIVE và toast bật, mini và khởi động ẩn tắt.
  Trường `selection_mode` dùng chung cho các tab Requests, nhận giá trị
  `sticky_row` (Dính hàng, mặc định nếu cấu hình cũ thiếu trường này)
  hoặc `fixed_pos` (Cố định vị trí). Chế độ Lượt không dùng trường này.
  Thay đổi trạng thái (kể cả token GitHub và cấu hình dịch nhập trong
  Cấu hình) được ghi gộp qua cùng một cổng 500ms: chỉ khi có thay đổi
  được đánh dấu hoặc cổng tới hạn mới snapshot trạng thái mọi tab và
  ghi đĩa; file được ghi nguyên tử qua tạm + đổi tên. Khi thoát
  (`on_exit` và nút Thoát trong Cấu hình) ghi nốt phần chưa tới cổng,
  để mở lại ứng dụng khôi phục đúng không gian làm việc. Số lỗi chưa xem trên tab và vị trí cuộn bảng không lưu.
  `github_token` và `translate_ai_key` lưu dưới dạng văn bản rõ trong JSON.
  Dịch mặc định dùng `translate_provider=google` và `translate_ai_protocol=chat`.
- `nh-logs.log` — log chẩn đoán, ghi nối từng dòng không đệm. Chỉ ghi
  sự kiện vận hành (khởi động, tray, hiện/ẩn cửa sổ, toast, cập nhật,
  font fallback, lỗi dịch). Log có thể chứa `request_id` và chi tiết lỗi. Chưa có cơ
  chế xoay vòng file log.
- `exports\` — file xuất CSV/JSONL/JSON.

## 9. Kiểm chứng và giới hạn đã biết

- `Cargo.toml` xác định binary `nh-logs` v0.1.20 tại `src/main.rs`.
  Mục §3–§8 mô tả hành vi phía client theo mã nguồn. Các quy tắc phía
  daemon là điều kiện tương thích mong đợi.
- Có thể kiểm tra bằng `cargo test --release` và `nh-logs --self-test [base_url]`.
  Self-test chọn URL theo thứ tự đối số, `NH_LOGS_BASE_URL`, rồi cấu hình.
  Dùng daemon thử nghiệm vì có thao tác gắn và gỡ tag.
- **NOT_VERIFIED** cho lần đối chiếu tĩnh này gồm kết quả build và test,
  hành vi daemon thật, tray và toast trên Windows, bộ nhớ idle, dịch vụ
  dịch trực tuyến và vòng tải, thay exe, khởi động lại.
- Chưa hỗ trợ: gửi token khi daemon đặt `NH_ADMIN_TOKEN`, deep-link
  tới leg trong giao diện web, hộp thoại chọn file khi export, xoay
  vòng file log, emoji màu.

## 10. Quyết định thiết kế

| # | Quyết định |
|---|---|
| D1 | Repo độc lập, ngoài repo NH Router |
| D2 | egui/eframe làm framework giao diện |
| D3 | Chi tiết request là panel dính phải, mặc định 460px, kéo đổi tỉ lệ |
| D4 | Chế độ Request giao trước, chế độ Lượt giao sau |
| D5 | Toast bật mặc định, chỉ cho `final_error`, có gộp chống spam |
| D6 | Nếu CSRF chặn ghi tag thì chấp nhận chỉ-đọc, không vòng qua backend (§3.1) |
| D7 | Theme mặc định `auto` theo hệ điều hành |
| D8 | Cache % = `cached ÷ input` |
| D9 | Nút X thu xuống tray; thoát hẳn qua menu tray/Cấu hình |
| D10 | Dịch theo yêu cầu (bấm mới dịch), ba nhà cung cấp Google/Bing/AI |
| D11 | Tự cập nhật bằng token chỉ-đọc nhập trong Cấu hình; kho phát hành giữ private |
| D12 | Tài liệu gồm SPEC, README, CHANGELOG; mỗi bản phát hành kèm mục CHANGELOG trong cùng luồng |

## 11. Quy ước phát hành

Phiên bản chỉ tăng đúng một lần cho mỗi đợt phát hành, tại thời điểm
đẩy code; commit, push, tag và mục CHANGELOG đi trong một luồng. `.github/workflows/release.yml`
hỗ trợ tag `v*` và `workflow_dispatch`, lấy phiên bản từ `Cargo.toml`
để đặt tên asset `nh-logs-v<version>-windows-x64.exe`. Tài liệu được rà soát lại trong cùng phiên làm việc mỗi khi hành
vi hoặc stack thay đổi.
