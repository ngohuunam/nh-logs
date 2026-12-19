# CHANGELOG — nh-logs

Lịch sử thay đổi theo [báo cáo triển khai](M1-REPORT.md). Các mục từ
v0.1.2 đến v0.1.20 dùng ngày phát hành ghi trong báo cáo (§13–34).
Các kết quả kiểm thử dưới đây thuộc từng đợt triển khai.
Xem [SPEC.md](SPEC.md) để biết hành vi hiện tại.

Quy ước: phiên bản tăng đúng một lần cho mỗi đợt phát hành, tại thời
điểm đẩy code; commit, push, tag và mục CHANGELOG đi trong một luồng.
Không bản phát hành nào thiếu mục CHANGELOG tương ứng.

## v0.1.30 — 2026-12-19

### Dropdown Client tự cập nhật (clientref-a)

- Sự kiện SSE `request_logged` ghi nhớ ngay client (id + nhãn) vào
  `known_clients` kể cả khi tab đang lọc không khớp — client mới vào
  dropdown tức thì, 0 API thêm.
- Mở dropdown Client tự discover một trang Requests không lọc client
  (`page=1`, `page_size=200` như F6), gộp vào `known_clients`; throttle
  tối đa 1 lần/60 giây, chạy nền không chặn UI; bỏ điều kiện
  chỉ-khi-trống cho đường này, đường khởi động F6 giữ nguyên. Không
  gọi `/api/clients`.
- Thêm 3 test khóa hai đường + throttle (SSE ghi client kể cả tab lọc
  không khớp + gộp không nhân đôi; throttle 60 giây và đường dropdown
  không phụ thuộc `known_clients`; query discover không lọc 200 hàng +
  F6 chỉ khi trống). `cargo test --release` 145/145 PASS. Render Xvfb
  + stub phát SSE client mới: dropdown hiện `Client Mới SSE` (ảnh
  `results/clientref-a-render-dropdown-sse.png`, đã tự xem). Chưa
  commit/push/bump/tag/release; NOT_VERIFIED: Windows thật, daemon thật.

### Nút refresh danh sách Client (clientref-b)

- Thêm nút icon refresh (`↻`, Inter có glyph còn `⟳` thiếu; tooltip
  “Cập nhật danh sách client”) ngay cạnh dropdown Client trong Bộ lọc
  nâng cao. Bấm là discover ngay, bỏ throttle 60 giây của đường mở
  dropdown (dùng lại đường discover clientref-a: một trang Requests
  không lọc, page 1, `page_size=200`, gộp qua `Msg::Clients` →
  `note_clients`; không gọi `/api/clients`), ghi mốc mới cho throttle
  tự động.
- Trong lúc chờ `Msg::Clients` nút bị disable và đổi nhãn `…`; về thì
  bật lại. Lỗi discover (kể cả lỗi tạo API client) được gửi về qua
  `Msg::Clients(Err)` và hiện ngắn gọn dưới bộ lọc nâng cao, không nuốt
  im lặng.
- Thêm test `manual_refresh_bypasses_throttle_and_loading_state_toggles`:
  bấm tay bỏ throttle 60 giây, đang tải thì chặn lượt mới, trạng thái
  tải bật/tắt, `Ok` gộp client mới, `Err` giữ lỗi hiển thị. Chưa
  commit/push/bump/tag/release; NOT_VERIFIED: Windows thật, daemon thật.

## v0.1.29 — 2026-12-18

### Sửa phân trang không tải khi có tải nền chạy dở

- Bấm Trang sau/Trang trước hoặc đổi 25/50/100 dòng/trang không còn
  bị kẹt trong hàng đợi khi đã có 2 lần tải bảng tự động/nền đang chạy
  (pagefix-a). Trước sửa, `start_tab_load` áp trần đồng thời
  `MAX_CONCURRENT_LOADS = 2` cho cả tải tay nên chỉ xếp
  `(uid, LoadKind)` vào `queued_loads`, trong khi UI đã đổi trang/số
  dòng và hiện "Đang tải lại..." nhưng không có GET mới nào được bắn.
  Nay chỉ Auto/Background mới xếp hàng; tải tay (phân trang, đổi
  cỡ trang, Tải lại, lọc/tab) luôn bắt đầu ngay, đồng thời bỏ yêu cầu
  cũ cùng tab còn trong hàng đợi để lần tay mới nhất thắng. Thêm test
  hồi quy khóa cổng này; `cargo test --release` 142/142 PASS.

## v0.1.28 — 2026-12-16

### Mặc định số dòng/trang

- Mặc định số dòng mỗi trang đổi 50 → 25 (page25-a, theo lệnh owner
  2026-12-16). UI đã có sẵn chỗ chọn 25/50/100 ở thanh phân trang và
  trong Cấu hình nên thêm cờ `page_size_chosen` (serde default false):
  config cũ `page_size=50` chưa có cờ được migrate một lần sang 25 khi
  nạp rồi lưu lại, đặt cờ true; chọn tay ở UI đặt cờ true nên về sau
  giữ nguyên lựa chọn. Giá trị khác 50 giữ nguyên; config thiếu
  trường dùng mặc định 25 (xem M1-REPORT §52).

## v0.1.27 — 2026-12-16

### Hiệu năng

- Bảng Requests và bảng Lượt chỉ còn định dạng/vẽ/tương tác các hàng
  nằm trong vùng nhìn thấy (thêm đệm 2 hàng mỗi phía) thay vì toàn bộ
  trang (50–100 hàng) mỗi khung hình. Chiều cao cuộn tổng cấp phát đúng
  một lần (spacer + hàng vẽ; bảng Lượt chỉ cập nhật chiều cao mở rộng từ
  chính hàng mở rộng), nên cuộn giữa không trống và cuối bảng không còn
  vùng trống thừa. Tooltip của ô chỉ dựng nội dung khi con trỏ thật sự
  nằm trên ô đó, không đổi nội dung hiển thị. Đo bằng stub (100
  hàng/trang): số hàng được định dạng mỗi khung hình giảm xuống còn
  khoảng số hàng nhìn thấy cộng đệm (xem M1-REPORT §44–45).
- Sửa vùng trống thừa cuối bảng Requests khi cuộn tối đa (perffix-c):
  closure cuộn của bảng này nay ép khoảng cách dọc giữa các allocate
  bằng 0 như bảng Lượt, để cursor khớp tọa độ sơn thật của hàng; trước
  sửa, khoảng cách dọc toàn cục 6px cộng phantom sau mỗi allocate
  khiến tổng nội dung phình thêm ~144px ở cửa sổ cuối và egui cho cuộn
  quá cuối thật. Hành vi nhìn thấy không đổi ngoài việc hết vùng trống
  thừa ở cuối bảng (xem M1-REPORT §46).
- Đường chèn dòng mới từ SSE đỡ tốn hơn (perffix-d): mỗi sự kiện đủ
  điều kiện chỉ còn dựng dòng một lần (trước đây dựng để kiểm tra rồi
  dựng lại khi chèn), sự kiện trùng hoặc không khớp bộ lọc bị chặn
  bởi các kiểm tra rẻ trước khi dựng dòng, payload bundle không còn
  bị sao chép nguyên khối khi chuẩn hóa, và các giá trị suy diễn
  outcome/client được mượn từ chuỗi sẵn có thay vì tạo chuỗi mới mỗi
  lần. Hành vi nhìn thấy và điều kiện chèn giữ nguyên (xem M1-REPORT
  §47).
- Số đếm chip từ facets không còn được tải lại ở mọi lần tải bảng
  (perffix-e): facets được cache theo chữ ký của các lọc nền mà
  facet giữ lại (bỏ client/outcome/cờ triage/phân trang; khoảng
  dùng preset thay mốc tuyệt đối trôi từng giây) với TTL 20 giây.
  Tải tự động/nền cùng chữ ký trong TTL bỏ qua GET facets và giữ
  số đếm đang hiển thị; tải tay, đổi chữ ký, chưa có facets hoặc
  quá TTL vẫn tải như trước. Lỗi facets giữ số cũ, không chặn bảng
  chính (xem M1-REPORT §48).
- Nhịp repaint nền đỡ tốn hơn (perffix-f): bỏ ba nhịp hẹn cứng —
  400ms vô điều kiện khi cửa sổ ẩn ở tray, 500ms khi còn toast, 5s
  khi LIVE rảnh — thay bằng hẹn đúng mốc kế tiếp sớm nhất (trần
  500ms chỉ khi chưa có mốc nào mà còn việc nền; có mốc thì mốc
  luôn thắng trần) (toast
  hết hạn đúng 10s, mốc "Mất kết nối" sau 15s im lặng byte, poll dự
  phòng và cổng tải tự động theo mốc sẵn có); không có mốc nào thì
  không hẹn frame nền, các thread nền tự đánh thức UI khi có kết
  quả. Cửa sổ ẩn mà không có toast nay đi đường tắt: vẫn xử lý tray,
  kết quả nền và tooltip nhưng không vẽ viewport toast rỗng mỗi
  frame. Toast, menu/tooltip tray và mốc Lost vẫn đúng lúc như
  trước (xem M1-REPORT §49).
- Gộp lưu cấu hình đỡ tốn hơn (perffix-g): token GitHub và cấu hình
  dịch nhập trong Cấu hình không còn ghi đĩa ngay mỗi ký tự — cùng
  đi qua cổng ghi gộp 500ms với trạng thái tab, snapshot mọi tab chỉ
  chạy khi có thay đổi hoặc cổng tới hạn, config ghi nguyên tử qua
  file tạm + đổi tên. Thoát thường (`on_exit`) và nút Thoát trong
  Cấu hình ghi nốt phần chưa tới cổng; riêng Quit từ tray ở pump đi
  thẳng `process::exit` nên chỉ trông vào bản ghi gộp 500ms, phần
  thay đổi trong <500ms cuối có thể chưa ghi. Khởi
  động chỉ tải trang khám phá client (200 hàng) khi chưa nhớ client
  nào; thread đọc dòng SSE đỡ một lần sao chép mỗi dòng. Hẹn hết
  hạn toast theo mốc đúng (F9) đã phủ bởi nhịp repaint F5 ở trên
  (xem M1-REPORT §50).

## v0.1.26 — 2026-12-16

### Thêm mới

- Dòng mới từ SSE được chèn thẳng vào bảng khi payload gửi đủ trường
  vẽ dòng (bundle `request` cho bảng Requests, `prompt` cho bảng Lượt
  của daemon v0.8.25; bản phẳng đủ timestamp/tokens cũng được): sự kiện khớp bộ lọc tab
  đang mở ở trang 1 thì dựng dòng tại chỗ, chèn đầu trang, cắt đuôi
  theo số dòng/trang, tổng +1 — không gọi API. Chống trùng theo mã
  request. Tab nền đã tải trang 1 và khớp cũng chèn tương tự, giữ
  nguyên số lỗi chưa xem. Payload thiếu trường (daemon cũ) giữ đường
  gộp tải 2 giây hiện tại làm dự phòng.
- SSE rớt kết nối rồi nối lại: đối chiếu API đúng một lần cho tab
  đang mở qua cổng gộp 2 giây. Không đối chiếu định kỳ.
- Đo tách nguồn (sseins-b): burst bundle trong cửa sổ sạch cho 0 GET
  `/api/logs`; quanh reconnect chỉ có poll dự phòng lúc rớt + đối chiếu
  đúng một lần sau khi nối lại (test chốt 112/112).

### Hiệu năng

- Tab đang mở không còn tải lại theo từng sự kiện LIVE: các sự kiện được
  gộp lại và tải thật tối đa một lần mỗi 2 giây, không tải chồng khi lần
  tải trước chưa xong. Tải tự động không còn gọi health mỗi lần (health
  chỉ đi kèm thao tác tay và khởi động); facets đi kèm lần tải đã gộp.
  Poll dự phòng 10 giây giữ nguyên nhịp nhưng đi qua cùng cổng gộp.
  Thao tác tay vẫn tải ngay. Tổng số lần tải bảng đồng thời tối đa 2.
  Đo bằng stub (100 sự kiện trong 10 giây): GET requests 22 → 2, health
  22 → 0. Luật pill/dirty và throttle tab nền 10 giây không đổi.
  Tải bù khi xong vẫn được giữ kể cả khi yêu cầu chỉ đến qua cờ dirty
  (không qua đường đánh dấu tự động), vẫn qua cổng 2 giây, không chồng.

## v0.1.25 — 2026-12-15

### Thêm mới

- Nút Changelog trên thanh trên cùng mở lịch sử thay đổi ngay trong
  ứng dụng, không cần mạng. Lần đầu mở sau cập nhật, ứng dụng tự
  cuộn đến phiên bản mới và tô nổi mục này. Đóng bằng × hoặc Esc
  để ghi nhớ đã xem và trở lại đúng tab, panel đang mở.

## v0.1.24 — 2026-12-15

### Sửa lỗi

- Tab nền không còn giữ dữ liệu cũ khi có log mới phù hợp. LIVE làm
  mới mỗi tab nền tối đa một lần trong 10 giây; nếu vẫn còn thay đổi
  khi mở tab, ứng dụng tải ngay tại trang và bộ lọc đang xem. Quy tắc
  pill “dòng mới” của tab đang mở không đổi.

## v0.1.23 — 2026-12-15

### Thêm mới

- Chọn nhiều client riêng cho từng tab Requests và Lượt. Menu tìm theo tên,
  chọn hoặc bỏ chọn các kết quả khớp. Danh sách lấy thêm từ log không lọc
  khi mở ứng dụng, kể cả khi tab đang mở chỉ theo dõi một client.
- Requests đặt Session trước Model, thu gọn cột Đường đi và giữ thiết lập
  hiện/ẩn, độ rộng cột đã lưu.

- Bảng Requests có hai chế độ chọn hàng trên thanh phân trang. Dính
  hàng (mặc định) giữ dải màu đậm theo request khi dữ liệu thay đổi
  và hiện lại khi mở đúng trang. Cố định vị trí giữ số thứ tự hàng
  và cập nhật panel chi tiết đang mở theo hàng mới ở vị trí đó.
  Ứng dụng ghi nhớ chế độ cho lần mở tiếp theo.

## v0.1.22 — 2026-12-15

### Thêm mới

- Tab xem log: mỗi tab giữ riêng chế độ Request/Lượt, toàn bộ bộ lọc,
  trang và panel chi tiết; tên tự sinh từ bộ lọc, bấm đúp đổi tên;
  nút + sao chép bộ lọc tab hiện tại; tab nền khớp lỗi cuối mới hiện
  số lỗi chưa xem. Phím tắt Ctrl+T/Ctrl+W/Ctrl+Tab.
- Panel chi tiết dính phải liền bảng theo chiều ngang (mặc định
  460px, kéo vách ngăn đổi tỉ lệ, nhớ độ rộng) thay lớp phủ 640px.
- Cột Session ở bảng Requests (Turn mặc định ẩn); menu Cột đánh dấu
  hiện/ẩn từng cột; kéo mép tiêu đề cột để chỉnh độ rộng, bấm đúp về
  mặc định; nhớ riêng cho Request và Lượt.
- Lọc Client thành danh sách chọn theo tên hiển thị thay ô nhập mã
  nội bộ.
- State bền: bộ tab, bộ lọc, trang, panel đang mở, lượt đang mở rộng,
  độ rộng panel và cột được khôi phục khi mở lại ứng dụng.
- Giao diện thiết kế lại theo mẫu đã duyệt: bảng màu navy, thẻ tab bo
  góc với vạch nhấn và viên số lỗi chưa xem, chip lọc dạng viên
  (Lỗi cuối đỏ), bo góc thống nhất cho nút/menu/ô nhập.

## v0.1.21 — 2026-12-14

- Màn Lượt vẽ tay theo lưới cột cố định như màn Request (header + mọi
  hàng chung một mảng tọa độ cột, clip cứng từng ô, tooltip tự vẽ) —
  trước đó hàng Lượt dùng layout ngang nên cột lệch theo độ dài badge
  từng hàng.
- Bấm cả hàng lượt để mở/thu gọn; bấm cả hàng request con để mở panel
  chi tiết (trước đó chỉ nút nhỏ mới có tác dụng).

## v0.1.20 — 2026-12-11

Theo báo cáo §34, [bản phát hành v0.1.20](https://github.com/ngohuunam/nh-logs/releases/tag/v0.1.20)
ứng với commit `96175158e001da80c9f1bcd26eef0fc7a4145102`. CI lần 21
thành công. Tệp `nh-logs-v0.1.20-windows-x64.exe` có 4.084.736 byte.

- Nút **Dịch** dưới thông báo lỗi trong panel chi tiết (banner lỗi cuối +
  lỗi từng attempt): bấm mới dịch sang tiếng Việt, bản dịch hiện dưới bản
  gốc, giữ nguyên bản gốc. Cache theo nhà cung cấp + nội dung.
- Bốn đường dịch, chọn trong Cấu hình → "Dịch thông báo lỗi" (đổi là tự
  lưu): **Google Translate** (mặc định, không key), **Bing Translator**
  (luồng web, không key), **AI endpoint** tương thích OpenAI với URL +
  API key + model tự cấu hình, hỗ trợ cả **Chat Completions**
  (`/v1/chat/completions`) và **Responses** (`/v1/responses`).
- reqwest thêm feature `socks` (đọc proxy hệ thống cho đường dịch).
- Kiểm chứng: 67/67 test, windows-gnu check 0 lỗi, smoke Xvfb đủ 4 đường
  (Google/Bing qua endpoint thật bằng python + stub cục bộ cho UI; AI
  Chat/Responses qua stub cục bộ). Gọi thẳng Google/Bing từ app trên máy
  Windows thật: chờ xác nhận trên máy Windows thật.

## v0.1.19 — 2026-12-11

- Sửa lỗi chữ Hán/Nhật/Hàn và các hệ chữ khác hiện thành "?": nạp font hệ
  thống làm fallback cuối chuỗi cho cả hai họ font (CJK: simhei/msyh/Deng/
  simsun/msjh; JP: YuGothR/meiryo/msgothic; KR: malgun/gulim; Scripts:
  segoeui), không nhúng font CJK vào binary. Log `fallback font <nhóm>: …`.
- Giới hạn đã biết: emoji màu không vẽ được (ab_glyph), có thể thành "?".
- Kiểm chứng: smoke Xvfb lỗi mẫu Trung/Nhật/Hàn/Nga hiện đủ.

## v0.1.18 — 2026-12-11

- Toast không còn vẽ cửa sổ to giữa màn hình mỗi lần hiện: viewport toast
  tồn tại thường trực, tạo ẩn một lần, hiện/ẩn bằng lệnh Visible (đặt vị
  trí + kích thước trước khi hiện), thay cơ chế tạo/huỷ cửa sổ theo toast.
- Kiểm chứng: smoke Xvfb hiện thẳng góc phải-dưới + tự ẩn sau hết hạn;
  nhịp chớp Windows/DWM chờ xác nhận trên máy Windows thật.

## v0.1.17 — 2026-12-10

- Token GitHub dán xong vẫn báo chưa có: bỏ ô "Admin token" gây dán nhầm
  khỏi Cấu hình (trường config giữ để tương thích), token GitHub tự lưu
  xuống đĩa ngay khi ô nhập đổi, câu báo lỗi chỉ rõ tên ô, HTTP 404 từ
  GitHub dịch thành hướng dẫn quyền repo.

## v0.1.16 — 2026-12-10

- Tự cập nhật từ GitHub Releases: nút Cập nhật trên topbar, kiểm tra lặng
  lẽ lúc mở, bấm là tải asset Windows + tự thay exe (đổi tên exe đang chạy
  thành `*.old.exe`) + khởi động lại. Repo private nên cần fine-grained
  PAT chỉ-đọc dán một lần trong Cấu hình (không nhúng token vào exe).
- Chưa kiểm chứng tại thời điểm phát hành: vòng tải/thay/khởi động lại
  thật trên Windows.

## v0.1.15 — 2026-12-10

- Nút X không ẩn cửa sổ — gốc rễ: cache cờ VISIBLE của winit lệch với
  trạng thái thật sau khi tray Show bằng Win32 thô, nên lệnh ẩn qua egui
  thành no-op vĩnh viễn. Sửa: ẩn cũng đi đường Win32 thô
  (`ShowWindow(SW_HIDE)`), Show gửi thêm `Visible(true)` để đồng bộ cache,
  subclass đóng cửa sổ đổi từ comctl32 sang tráo window proc
  (`SetWindowLongPtrW`, log `verified=1`).
- Hành vi nút X chờ xác nhận trên máy Windows thật.

## v0.1.14 — 2026-12-10

- Tooltip bảng hẹp dọc bất thường (Area của egui nhớ kích thước theo id,
  vòng lặp tự khoá ~55px): tooltip tự sơn bằng layer painter, đo galley
  theo font thật, không còn trạng thái kích thước.
- Cuộn bảng bị kéo ngược về hàng đã chọn (`scroll_to_me` gọi mỗi frame):
  chỉ phím ↑/↓ mới yêu cầu cuộn tới hàng, đúng một frame.

## v0.1.13 — 2026-12-10

- **Mini mode**: cửa sổ tắt trang trí, chỉ còn đúng 3 dòng log, cao 80px,
  nền trong suốt 65% (Win32 layered window), kéo di chuyển ngay trên dải,
  bung ra bằng double-click / F9 / menu tray; trạng thái được nhớ.
- **Toast thành cửa sổ riêng** always-on-top neo góc phải-dưới màn hình,
  tự hết hạn 10 giây; bấm thẻ mở cửa sổ chính + chi tiết, bấm × chỉ tắt
  (sửa lỗi × vừa tắt vừa mở chi tiết).
- **Toast dự phòng theo diff**: SSE đứt vẫn bắn toast từ dòng final_error
  mới ở trang 1 (chống trùng theo request_id), kèm log chẩn đoán.

## v0.1.12 — 2026-12-09

- Nhãn "Đang tải lại…" không còn đẩy bảng nhảy mỗi lần có record mới:
  chỉ báo chuyển xuống thanh phân trang cố định.

## v0.1.11 — 2026-12-09

- Cột Đường đi bị cắt "XING-2 …": vùng badge cố định chỉ trừ khi hàng
  thật sự có badge.
- Chớp cửa sổ khi khởi động ẩn: sinh cửa sổ ngoài màn hình (1×1 tại
  -32000,-32000) khi `start_in_tray`, khôi phục hình học khi mở từ tray.
- Subclass chặn thêm `WM_SYSCOMMAND/SC_CLOSE` ngoài `WM_CLOSE`.
- Version vào tiêu đề cửa sổ: "NH Logs v<x.y.z>".

## v0.1.10 — 2026-12-09

- Chặn `WM_CLOSE` bằng window subclass: bấm X ẩn xuống tray ở mức OS,
  không phụ thuộc frame egui.

## v0.1.9 — 2026-12-09

- Nhớ cấu hình đầy đủ: bộ lọc, outcome/"Chỉ lỗi", triage, LIVE, vị trí +
  kích thước cửa sổ (tự ghi gộp tối đa 1 lần/2 giây).
- Cột Giao thức nới 62→86px (badge RESP→OAI hết clip), vùng badge 232px.
- Toàn bảng một cỡ chữ 12; startup hide watcher canh giấu cửa sổ 5ms.

## v0.1.8 — 2026-12-09

- Bảng Requests vẽ tay hoàn toàn bằng painter: header và mọi hàng sơn tại
  đúng một mảng tọa độ cột, badge tại x cố định, clip cứng từng ô — hết
  lệch cột/nhảy badge.

## v0.1.7 — 2026-12-09

- Badge đo bề rộng theo font thật, không wrap/phình quá hàng; chữ Đường
  đi cắt theo pixel đo thật; nút "Chỉ lỗi" bật/tắt hai chiều.

## v0.1.6 — 2026-12-09

- Show cửa sổ từ tray bằng Win32 trực tiếp (`ShowWindow` +
  `SetForegroundWindow`, khớp HWND theo tiêu đề + PID), không qua lệnh
  viewport của egui.

## v0.1.5 — 2026-12-09

- Thread pump tray tự thực thi Quit/Show/OpenWebUi tại chỗ thay vì chờ
  `update()` (viewport ẩn thì không frame nào chạy).

## v0.1.4 — 2026-12-09

- Hai đường nhận sự kiện tray độc lập + log chẩn đoán
  `%APPDATA%\nh-logs\nh-logs.log`. Log này chứng minh `update()` không
  chạy lại khi cửa sổ ẩn — nền cho v0.1.5/v0.1.6.

## v0.1.3 — 2026-12-08

- SSE tự nối lại thật: thread đọc dòng riêng, watchdog im lặng 20 giây,
  ticket mới + backoff 1/2/4/8 giây, keepalive nuôi liveness.
- Tray pump riêng đánh thức egui; double-click tray hiện cửa sổ; nút
  Thoát trong Cấu hình; mở Web UI bằng `rundll32 url.dll,FileProtocolHandler`.

## v0.1.2 — 2026-12-07

- Sau phản hồi chạy thật đầu tiên: bỏ cửa sổ cmd
  (`windows_subsystem = "windows"`), hàng mỏng pitch 25px, humanize độ
  trễ, cột Đường đi flex + số căn phải, chip `sess n/m (max)`, outcome
  chips có số đếm từ facets, preset thời gian + chip triage, SSE gửi
  `Origin` + `Sec-Fetch-Site` same-origin (thiếu là daemon trả 403),
  poll dự phòng 10 giây khi SSE mất.

## v0.1.1 — logo hoàn thành ngày 2026-12-07

Báo cáo §12 ghi nhận [bản phát hành v0.1.1](https://github.com/ngohuunam/nh-logs/releases/tag/v0.1.1)
và tệp Windows. Ngày phát hành cụ thể là `NOT_VERIFIED`.

- Logo nh-logs (theo logo NH Router, cột phải tách ba đoạn như dòng log)
  gắn icon cửa sổ/tray/exe (8 size trong PE).

## v0.1.0 — hoàn thành M1–M4 ngày 2026-12-07

Báo cáo §11 ghi ngày hoàn thành. Ngày phát hành v0.1.0 là `NOT_VERIFIED`.

- Bản đầu: M1–M4 trong một đợt — bảng Requests + chip outcome + lọc +
  phân trang, panel chi tiết + Wire 4 chặng + diagnostics + sao chép,
  tab Lượt + tags ghi/xóa + export CSV/JSONL/JSON, SSE live + tray +
  toast final_error có gộp chống spam, phím tắt, theme auto/light/dark.
- Stack chốt từ đầu và giữ tới nay: eframe/egui 0.29 glow-only, reqwest
  blocking + rustls, thread nền std + mpsc (không tokio), config JSON
  (không TOML). CI GitHub Actions build Windows theo tag `v*`.
