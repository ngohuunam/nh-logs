# SPEC — nh-logs: App Rust native xem Logs NH Router (Logs-only)

- **Trạng thái:** ĐÃ DUYỆT 2026-12-07 (§14 chốt hết theo đề xuất) — đang code M1
- **Ngày:** 2026-12-07
- **Phạm vi chốt với chủ dự án:** chỉ màn **Logs** của NH Router. Các màn setup
  (Dashboard / Routing Studio / Providers / Clients) dùng nguyên Web UI cũ —
  cấu hình đặt một lần, chạy hoài; app này chỉ để **theo dõi request lỗi hằng ngày**.
- **Nguồn sự thật đã đối chiếu trực tiếp trong repo `nh-router` (v0.3.7):**
  - `ui/src/screens/screen-logs.ts` — hành vi Logs Web UI đang chạy (nguồn chuẩn cho V1)
  - `ui/src/api/client.ts` — cơ chế SSE ticket + reconnect
  - `ui/src/lib/format-vi.ts` — `formatErrorStageBadge`, `formatTurnErrorStageBadge`, format số/giờ
  - `app/atoms/L4b_http/http_logs_dashboard/atom.py`, `http_logs_tags_export/atom.py`,
    `http_logs_diagnostics/atom.py`, `http_health_sse/atom.py` — hợp đồng API thật
  - `app/atoms/L0_foundation/principal_auth/atom.py` + `L4b_http/http_control_support/atom.py` — auth control-plane
  - `docs/design/UI-SPEC.md` §14 + `docs/design/COMPONENTS.md` §V/W/X/Y/AD/AE — đặc tả thiết kế gốc
  - `ui/src/styles/tokens.css` — bảng màu light/dark

> **Nguyên tắc khi có mâu thuẫn:** code Web UI đang chạy (`screen-logs.ts` + API atoms)
> thắng tài liệu thiết kế. §14 UI-SPEC mô tả nhiều bộ lọc hơn bản đã triển khai
> (xem §3.3 — Bảng chênh lệch); V1 bám bản đã triển khai.

---

## 1. Mục tiêu & không-mục-tiêu

### 1.1 Mục tiêu
1. Thay việc mở Chrome (nhiều process, ~350–700 MB) bằng **1 app native treo cả ngày**:
   ngân sách **≤ 50 MB RAM idle**, **~0% CPU khi không có request mới**, 1 file `.exe`.
2. Việc chính: **phát hiện và xử lý request lỗi** — nhìn 1 dòng biết request chết ở đâu
   (leg nào, lớp lỗi gì, đã failover cứu được không), mở chi tiết thấy từng attempt +
   wire trace, đủ thông tin để quyết định sửa cấu hình ở Web UI/`nhctl`.
3. LIVE qua SSE: request mới chảy vào như Web UI, có trạng thái kết nối rõ ràng.

### 1.2 Không-mục-tiêu (V1)
- Không sửa cấu hình routing (không draft/commit, không sửa leg/provider/client/key).
  Hành động "Mở leg trong Studio" của Web UI được thay bằng **"Mở Web UI đúng leg đó"**
  (deep-link trình duyệt) — xem §9.3.
- Không thay backend: **không sửa file nào trong repo `nh-router`** (kể cả `ui/` — Rule B10).
  App là repo độc lập, chỉ là HTTP/SSE client của control-plane API hiện có.
- Không xem Dashboard/Providers/Clients/Studio dạng native.
- Không lưu log riêng, không DB riêng: mọi dữ liệu lấy từ API tại thời điểm xem
  (ngoại trừ cache hiển thị trong RAM và file cấu hình nhỏ của chính app, §10).

---

## 2. Kiến trúc & stack

```
┌─────────────┐   REST /api/logs/*  ┌──────────────────────────────┐
│  nh-logs    │ ──────────────────► │ NH Router daemon (Python)    │
│  (Rust)     │   POST /api/sse/    │ 127.0.0.1:8000 (mặc định)    │
│  egui/eframe│ ◄── ticket ──────── │ FastAPI + SQLite WAL         │
│  + tokio    │   SSE  /api/events  │ /health                      │
└─────────────┘ ◄══════════════════ └──────────────────────────────┘
        │  thu xuống tray khi đóng cửa sổ (không thoát)
        └─ toast Windows khi có final_error mới (mặc định BẬT, tắt được)
```

| Hạng mục | Chọn | Lý do / ghi chú |
|---|---|---|
| UI | **egui + eframe** (winit + wgpu/glow) | Đã quen tay qua các app CPUI/Koine; immediate-mode hợp bảng + filter; repaint theo sự kiện (`request_repaint` khi có SSE) để giữ CPU idle ~0% |
| Runtime | tokio (multi-thread, nhưng giới hạn worker = 2) | 1 task HTTP, 1 task SSE |
| HTTP | reqwest (rustls, **không** OpenSSL) | Exe tĩnh, khỏi phụ thuộc DLL hệ thống |
| JSON | serde + serde_json | Struct khớp §5 |
| Tray | tray-icon + tao/winit event loop của eframe | Thu/xuống tray, badge số lỗi chưa xem trên tooltip tray |
| Toast | notify-rust (Windows toast) hoặc WinRT trực tiếp | Chỉ `final_error` mới (§9.1) |
| Clipboard | arboard | "Sao chép lỗi đầy đủ", "Sao chép request_id/JSON" |
| Mở trình duyệt | open crate | Deep-link Web UI (§9.3) |
| Font | Inter (nhúng, subset nếu cần) + fallback system | Khớp UI-SPEC §1; số liệu dùng Inter, mono cho request_id/model/code |
| Đóng gói | `cargo build --release`, 1 exe; cấu hình tại `%APPDATA%\nh-logs\config.toml` | Không installer ở V1 |

**Cấm:** không WebView, không Electron/Tauri (mục tiêu là thoát khỏi chi phí trình duyệt);
không unsafe ngoài những gì crate nền tự chứa.

---

## 3. Bề mặt dữ liệu — hợp đồng API (đã verify trong code backend)

### 3.1 Auth — điểm phải hiểu đúng
- Mọi endpoint `/api/logs/*` đi qua `require_control_ctx` → `build_ui_admin_context`:
  - Nếu env `NH_ADMIN_TOKEN` **chưa đặt** (cấu hình thường lệ trên máy cá nhân):
    chỉ chấp nhận **loopback** + kiểm tra CSRF same-origin. Với method an toàn (GET)
    và client không phải trình duyệt (không gửi `Origin`), kiểm tra này qua được — app Rust
    gọi thẳng như `curl` được. **Không gửi** các header `Authorization`, `x-api-key`,
    `x-goog-api-key`, `x-agent-id`, `x-agent-token` (backend chủ động từ chối các header
    này khi `NH_ADMIN_TOKEN` chưa đặt — `http_control_support`).
  - Nếu `NH_ADMIN_TOKEN` **đã đặt**: backend đòi token khớp (hằng số thời gian).
    App phải có ô cấu hình token (§10) và gửi theo đúng cách `_extract_token` chấp nhận
    — **cách trích token chính xác phải verify ở M1 bằng test thật** (§12, T-AUTH-2),
    không suy đoán trong spec này.
- Hệ quả: app **chỉ chạy cùng máy** với daemon (loopback). Không hỗ trợ xem log từ xa ở V1.

### 3.2 Danh mục endpoint V1 dùng

| # | Endpoint | Dùng để | Ghi chú đã verify |
|---|---|---|---|
| A1 | `GET /health` | Chấm trạng thái daemon trên topbar | Trả `status, version, routing_version, catalog_revision, active_streams` |
| A2 | `GET /api/logs/requests?page&page_size&q&outcome&leg_id&cache_status&request_type&client_id&tag&error_class&warning_code&trace_id&since_ts` | Bảng Theo Request | `page_size` 1–200 (UI dùng 25/50/100, mặc định 50). Trả `{total, summary, items[]}` |
| A3 | `GET /api/logs/turns?<cùng tham số A2>` | Bảng Theo Lượt | Trả `{total, summary, items[]}` |
| A4 | `GET /api/logs/requests/{id}` | Chi tiết request | 404 nếu không có |
| A5 | `GET /api/logs/requests/{id}/diagnostics` | Panel Wire 4 chặng + sự kiện chẩn đoán | Trả `{request_id, trace_id, diagnostics[], summary}`; sự kiện `NH_WIRE_TRACE`/`NH_WIRE_ANOMALY` mang `wire_shape` (object hoặc JSON string — phải parse cả hai) |
| A6 | `GET /api/logs/turns/{session_id}/{turn_id}/requests?offset&limit` | Request con của 1 lượt | UI gọi `limit=10` từng đợt; trả `{items[], turn_totals.cnt}` |
| A7 | `GET /api/logs/tags` | Danh sách tag sẵn có | Trả `{tags:[{tag}]}` |
| A8 | `POST /api/logs/requests/{id}/tags` body `{tag}` | Gắn tag | Tag ≤ 64 ký tự, ký tự in được. **Ghi duy nhất của app** — cần qua kiểm CSRF (§12 T-AUTH-3) |
| A9 | `DELETE /api/logs/requests/{id}/tags/{tag}` | Gỡ tag | Như A8 |
| A10 | `GET /api/logs/export?format=csv\|jsonl\|json&view=requests\|turns&<filters>&max_rows` | Xuất file | Mặc định API: `jsonl`, `max_rows` 10.000 (tối đa 50.000). App lưu qua dialog chọn file |
| A11 | `POST /api/sse/ticket` → `GET /api/events?ticket=…` | Kênh LIVE | Ticket **dùng 1 lần**, ngắn hạn. Xem §3.4 |

Lỗi HTTP: body dạng FastAPI `{detail: string | {errors[], message}}` — app parse như
`parseErrorResponse` của Web UI và hiện nguyên văn message trong toast/hộp lỗi.

### 3.3 Bảng chênh lệch: UI-SPEC §14 (thiết kế) ↔ bản Web UI đã triển khai ↔ V1 Rust

| Hạng mục | §14 thiết kế | Web UI thật (screen-logs.ts) | V1 Rust |
|---|---|---|---|
| Ô tìm | request/session/turn/prompt/route_reason | `q` (placeholder: request_id, session, prompt, leg) | Như Web UI |
| Khoảng ngày Từ–Đến + preset | Có | **Không có trong UI**; API chỉ có `since_ts` (1 mốc) | Preset 1H/24H/7N/30N/60N → `since_ts = now − preset`; "Tất cả" = không gửi. **Không** làm Từ–Đến (API không hỗ trợ đầu trên) |
| Lọc Client / Provider / Model / Key | Có | Không có trong UI (API có `client_id`, không có provider/model/key) | Chỉ `client_id` dạng ô text ở bộ lọc nâng cao (API có sẵn); Provider/Model/Key: **ngoài V1** |
| Lớp lỗi (5xx/429/4xx/timeout/stream) | Có | Không có trong UI; API có `error_class` | Đưa vào bộ lọc nâng cao (API có sẵn, chi phí thấp) — điểm V1 **hơn** Web UI |
| Đối soát (verification) | Có | Không | Ngoài V1 (API logs hiện tại không nhận tham số này) |
| Chip kết quả | — | Tất cả / 200 (Thành công) / Đã cứu (`recovered`) / Lỗi cuối (`final_error`) / Cổng chặn (`gate_blocked_only`) | Giữ nguyên 5 chip |
| Lọc nâng cao đã triển khai | — | Leg ID (text), Cache (hit/miss), Loại request (TEXT_TOOL/VISION/IMAGE/VIDEO) | Giữ nguyên + thêm `client_id`, `error_class`, `tag` |
| Xuất file | JSONL mặc định / CSV / JSON | Chỉ nút CSV | Cả 3 định dạng (API hỗ trợ sẵn) |

### 3.4 SSE — sao chép đúng hành vi Web UI (`client.ts`)
1. `POST /api/sse/ticket {}` → lấy `ticket` → mở `GET /api/events?ticket=<url-encoded>`.
2. Chỉ nghe 4 event: `connected`, `snapshot_reloaded`, `routing_committed`, `request_logged`.
   Với Logs, chỉ `request_logged` làm mới dữ liệu; 2 event routing chỉ cập nhật
   `routing_version` hiển thị ở topbar.
3. Reconnect: backoff `min(10s, 1s × 2^(n−1))` (n = số lần đứt liên tiếp, mũ chặn ở 3);
   quá **15 giây** không kết nối được → trạng thái "Mất kết nối" (vẫn tiếp tục thử).
   Mỗi lần reconnect phải xin **ticket mới** (ticket cũ đã tiêu).
4. Trạng thái kết nối 3 mức như Web UI: `connected / reconnecting / lost`, hiện ở topbar
   kèm chấm LIVE (đang chảy / đứng yên khi Tạm dừng hoặc mất kết nối).

---

## 4. Mô hình dữ liệu (serde, khớp struct TS đang chạy)

Định nghĩa đầy đủ theo `LogRequestItem`, `LogTurnItem`, `WireTraceShape`,
`WireStageSummary`, `WireAnomalyItem`, `DiagnosticEventItem`, `LogDiagnosticsResponse`
trong `screen-logs.ts`. Các điểm dễ sai:

- `timestamp`, `started_at`: **epoch giây** (float/int); nếu giá trị > 1e12 thì là mili-giây
  (đúng guard của `formatTime`). Giờ hiển thị theo múi giờ máy (Asia/Saigon trên Lenovo).
- `cache_pct`: có thể `null` → tính lại `cached ÷ input` (§7.2, công thức theo cách tính của model/provider — chốt 2026-12-07).
- `path_summary`: chuỗi leg nối bằng `" -> "` (backend khóa định dạng này — xem 9 điểm
  khóa FE); hop chứa `(gate)` là hop bị cổng chặn. Parse đúng hàm `parseHops` của Web UI.
- `attempts[]` (trong chi tiết): `attempt_no, leg_id, provider_id, model_id, dst_proto,
  key_masked, status_code, attempt_kind` (`gate_blocked` | khác), `error_class,
  latency_ms, script_action, gate_reason, error_message`.
- Mọi trường lạ từ API: **bỏ qua, không lỗi** (serde default) — backend thêm trường
  không được làm app chết.

---

## 5. Màn hình duy nhất — bố cục

```
┌ Topbar ─────────────────────────────────────────────────────────────────┐
│ ◉ NH Logs  v<daemon> · routing v<n>   ● LIVE  [Tạm dừng]  ⚙ Cấu hình │
│                                          [Chỉ lỗi]  ← preset 1-click   │
├ Thanh lọc ──────────────────────────────────────────────────────────────┤
│ [Tìm request_id, session, prompt hoặc leg…        ] (chip:) Tất cả |   │
│   Thành công | Đã cứu | Lỗi cuối | Cổng chặn                           │
│ ▸ Bộ lọc nâng cao: Leg ID [____] Cache [▾] Loại [▾] Client [____]      │
│   Lớp lỗi [▾] Tag [▾] Khoảng [24H ▾]        [Đặt lại bộ lọc] [CSV ▾]  │
├ Dòng tóm tắt ───────────────────────────────────────────────────────────┤
│ Tổng 1.234 dòng · Cache 61% · Chi phí 412.600đ        (chế độ Request)  │
│ Tổng 87 lượt · Cache TB 58% · TB 4.210đ/lượt          (chế độ Lượt)    │
├ Bảng ───────────────────────────────────────────────────────────────────┤
│ Thời gian │Loại│ Client │ Model │Giao thức│ Đường đi / Nguồn lỗi │     │
│ Tokens/Cache │ Độ trễ │ Chi phí │ Tags                                 │
│ … 50 dòng/trang, dòng final_error nền đỏ nhạt …                        │
├ Phân trang ─────────────────────────────────────────────────────────────┤
│ Tổng n dòng · [50 ▾] dòng/trang · ‹ 1 2 3 … › · [Có n dòng mới ↑]      │
└─────────────────────────────────────────────────────────────────────────┘
Click 1 dòng → Panel chi tiết trượt từ phải (rộng ~640px, §6).
Chế độ Lượt: danh sách turn-row mở rộng tại chỗ (§6.4), không qua bảng.
```

- Chuyển chế độ: segmented **[Theo Request | Theo Lượt prompt]** trên topbar khu vực bảng
  (đúng 2 chế độ, không có chế độ Session — đã chốt từ 2026-11-19).
- Đóng cửa sổ (✕) = **thu xuống tray**, không thoát. Thoát hẳn chỉ qua menu tray.
- Kích thước mặc định 1440×860, nhớ vị trí/kích thước qua các lần mở (§10).

### 5.1 Cột bảng Theo Request (khớp `screen-logs.ts`, giữ nguyên thứ tự)
1. **Thời gian** — 2 dòng: `HH:MM:SS` chính, `DD/MM/YYYY` phụ muted (hàng cao ~48px như Web).
2. **Loại** — badge chữ + màu theo loại: TEXT_TOOL (badge label "TEXT + TOOL") xanh dương,
   VISION tím, IMAGE ("SINH ẢNH") hồng, VIDEO ("SINH VIDEO") vàng — ánh xạ
   `chainLabelForType`/`chainVariantForType`, không bao giờ chỉ bằng màu.
3. **Client** — badge, rút giữa (truncate-middle 16 ký tự, giữ 7 đầu + 5 cuối) khi dài,
   tooltip là tên đầy đủ.
4. **Model** — mono, `—` khi trống.
5. **Giao thức** — badge bridge từ `src_proto`/`protocol` qua `formatBridgeBadge`
   (có bridge → variant info; không có dữ liệu → `—`).
6. **Đường đi / Nguồn lỗi** — ô trung tâm: path-cell (§6.1) + dưới nó là badge
   Nguồn lỗi (§7.1) và badge `⚠ Wire (n)` khi `drift_count > 0`.
7. **Tokens / Cache** — `In x | Out y | Cache z | p%` (§7.2), tooltip số đầy đủ.
8. **Độ trễ** — `n ms` (phân cách nghìn bằng dấu chấm).
9. **Chi phí** — VND dạng `412.600đ`.
10. **Tags** — chip, không có nút ✕ ở bảng.

### 5.2 Hàng ở chế độ Lượt (turn-row, COMPONENTS §W)
Thời gian bắt đầu (đủ ngày+giờ) · Client · Turn (`turn_id` + session rút gọn) ·
Số request · Loại (danh sách) · Tokens In/Cache/Out + Cache % · Chi phí ·
Độ trễ · Badge trạng thái lượt (§7.3) · Tags. Mở rộng: dòng tổng lượt ở đầu vùng mở,
request con nạp **từng đợt 10** + nút "Hiện thêm 10 (còn n)"; click request con → panel chi tiết §6.

---

## 6. Chi tiết request (panel phải)

Mở khi click dòng (Request) hoặc request con (Lượt). Tải **song song** A4 + A5
(`Promise.allSettled` của Web UI): A4 lỗi → báo lỗi, không mở; A5 lỗi → vẫn mở,
phần Wire hiện "Chưa có bản ghi Wire Trace".

### 6.1 Path-cell (COMPONENTS §V)
- Dạng nén: `A-1 ✕ 5xx → B-1`; cổng chặn: `A-2 ⛔ cổng: … → B-1` (chữ xám, **không tính lỗi**);
  đi thẳng: `A-1`. Quá 3 leg → `… (+n leg)`, đầy đủ xem ở chi tiết.
- Mọi leg đều lỗi → cả ô họ màu error. Dưới path (chỉ với `final_error`): 1 dòng trích
  `final_error_message` rút gọn.

### 6.2 Đầu panel
Badge loại · Client · Model (mono) · badge giao thức · `HTTP <status_code>` ·
badge Nguồn lỗi · Tokens/Cache · `Chi phí · Độ trễ` · `route_reason` (ở đầu attempt-list).

### 6.3 Attempt-list (COMPONENTS §X)
Mỗi attempt 1 dòng đánh số `#n` thường (không số khoanh): leg · provider · model ·
`src→dst proto` · key che · HTTP status · kết quả (`gate_blocked` → "Cổng chặn",
status ≥ 400 → lỗi) · latency · `script_action` · `gate_reason` · `error_message` ·
`error_class`. Hành động trên từng attempt:
- **Lọc theo leg này** — đóng panel, đặt filter Leg ID = leg đó, về trang 1.
- **Mở leg trong Web UI** — §9.3.
Khi `attempts` rỗng: hiện `route_reason` thay thế (đúng fallback của thiết kế §X).

### 6.4 Wire 4 chặng (Zero-Content) + chẩn đoán
- Tiêu đề "Kiểm tra Wire 4 chặng (Zero-Content)" + badge mode (`SSE Stream`/`JSON`) +
  badge `error_stage` (khi khác `ok`) + badge tổng: "Chuẩn Wire" (success) khi
  `ok != false`, 0 anomaly, 0 healed; ngược lại "⚠ n bất thường · Tự vá m khung" (warning).
- 4 thẻ chặng: `1. Client Req · 2. Upstream Req · 3. Upstream Res · 4. Client Res`,
  mỗi thẻ: protocol (mono), badge Bỏ qua/Hợp lệ/Cảnh báo, dòng meta ghép ` · ` theo đúng
  thứ tự Web UI (msgs/inputs/contents/tools/thinking/frames/terminal/HTTP/err/choices/
  candidates/stop/status/keys tối đa 6), timeline chip `ev ×count`.
- Danh sách anomaly: `<stage>: <code> — <detail> (Đã tự vá)`.
- Sự kiện chẩn đoán khác (không phải WIRE_TRACE/WIRE_ANOMALY): collapsible
  "Sự kiện chẩn đoán khác (n)": `event_code · message_redacted|field` + badge severity
  (ERROR→error, WARNING→warning, còn lại neutral).
- **Zero-Content là bất biến:** panel chỉ hiện siêu dữ liệu hình dạng wire —
  tuyệt đối không hiện nội dung prompt/response (kể cả khi API lỡ trả — app không render).

### 6.5 Tags trong panel (COMPONENTS §Y)
Thanh tag: chip có ✕ để gỡ (A9); "+ Tag": ô nhập + danh sách tag sẵn có (A7) để chọn,
gắn/gỡ hiệu lực ngay (A8/A9), xong tải lại chi tiết + bảng. Chip cao 20–22px,
chấm màu theo bảng 8 màu cố định của backend (`color_index`).

### 6.6 Hành động sao chép
- Sao chép request_id · Sao chép lỗi đầy đủ (attempt cuối + `final_error_message`) ·
  Sao chép JSON chi tiết (nguyên payload A4).

---

## 7. Quy tắc hiển thị lỗi & format (sao chép nguyên văn logic Web UI)

### 7.1 Badge Nguồn lỗi cho request — `formatErrorStageBadge`, theo đúng thứ tự ưu tiên
| Điều kiện (kiểm từ trên xuống) | Nhãn | Họ màu |
|---|---|---|
| `outcome_category = gate_blocked_all` | AND-Gate chặn | warning |
| `outcome_category = unassigned_type` | Chưa gán dây | warning |
| `outcome_category = client_disabled` | Client tắt | neutral |
| `outcome_category = client_4xx` | Client 4xx | warning |
| `final_error_class = client_disconnected` hoặc status 499 | Client ngắt (499) | neutral |
| `final_error_class = ssrf_blocked` | SSRF chặn | error |
| `final_error_class = timeout` hoặc status 504 | Upstream Timeout | error |
| `final_error_class = stream_error` | Đứt luồng SSE | error |
| `final_error_class = 429` hoặc status 429 | Upstream 429 | warning |
| `outcome_category = recovered` | Đã cứu | warning |
| `outcome_category = final_error` hoặc status ≥ 400 | `Upstream <status>` (≥500/≥400) hoặc "Lỗi upstream" | error |
| còn lại | (không badge) | — |

Tooltip của badge = `final_error_message` (hoặc câu mặc định tương ứng trong `format-vi.ts`).

### 7.2 Nhuộm hàng & format số
- Chỉ `final_error` (thất bại cuối cùng, hết dây) mới **nhuộm nền đỏ nhạt + badge error**.
  Đã cứu (`recovered`): hàng trắng, dấu ✕ chỉ ở path-cell. Client 4xx: badge xám,
  không nhuộm, không tính lỗi router.
- Lượt lỗi ⇔ `turn_status = error` (mọi request đều lỗi) → nhuộm như trên; lượt có
  request lỗi nhưng đã cứu → hàng trắng + badge §7.3.
- Số: phân cách nghìn bằng **dấu chấm** (`12.483`), rút gọn ở bảng dạng `48,2k`
  (dấu phẩy thập phân kiểu VN — theo `formatNumber`/`formatShort` hiện hành, verify khi code M1);
  VND: `412.600đ`. Cache % = `cached ÷ input`, làm tròn nguyên,
  mẫu số 0 → `—`, ≥ 50% tô teal (họ cache). **Công thức này theo cách tính của
  model/provider (chốt của chủ dự án 2026-12-07):** router chuẩn hoá usage theo
  CanonicalUsage inclusive — `cached_tokens` là một phần *nằm trong* `input_tokens`
  (uncached = input − cached − cache_write), nên `cached ÷ input` mới đúng;
  công thức `cached ÷ (input + cached)` từng ghi ở UI-SPEC §14 là sai (đếm trùng
  cached hai lần) — app dùng đúng `calcCachePct` của Web UI đang chạy
  (cached kẹp trần ở input).
- Thời gian: `HH:MM:SS` + `DD/MM/YYYY` (2 dòng, §5.1.1).

### 7.3 Badge lỗi cấp lượt — `formatTurnErrorStageBadge`, đúng thứ tự ưu tiên
timeout → stream_error → ssrf_blocked → 429 → `AND-Gate chặn (n)` (gate_blocked_count) →
Chưa gán dây (unassigned_count) → Client tắt → Client 4xx → Client ngắt (499) →
Upstream 5xx → Upstream 4xx → "Lỗi upstream" (turn_status=error) → `Đã cứu (n)` (recovered_count).
Nhãn/họ màu theo đúng hàm gốc.

---

## 8. Hành vi LIVE & phân trang

- Phân trang **phía server, lazy tuyệt đối**: chỉ tải trang hiện tại (25/50/100, mặc định 50);
  đổi filter/chế độ/kích thước trang → về trang 1. Không bao giờ tải toàn bộ log.
- SSE `request_logged` đến: đang ở trang 1 & không Tạm dừng → tải lại trang 1 (không skeleton);
  đang ở trang khác → tăng bộ đếm pill **"Có n dòng mới — về trang 1"**, không tự xô trang.
- **Tạm dừng (Pause)**: đóng băng bảng (dòng mới chỉ tăng bộ đếm chờ), chấm LIVE đứng yên;
  Tiếp tục → tải lại trang 1.
- Tải lần đầu: skeleton 5 dòng; lỗi tải: hộp lỗi + nút Thử lại (như `nh-loading variant=error`).
- Rỗng theo filter: trạng thái rỗng "Chưa có request nào khớp bộ lọc" + nút Đặt lại bộ lọc.

---

## 9. Phần native cộng thêm (lý do tồn tại của app)

### 9.1 Toast khi có lỗi cuối
- Chỉ bắn toast Windows cho `final_error` **mới** nhận qua SSE (không bắn cho recovered,
  gate_blocked, client_4xx). Nội dung: `HH:MM:SS · <client> · <model> · <badge nguồn lỗi>`
  + dòng path rút gọn. Click toast → mở app, mở sẵn panel chi tiết request đó.
- Chống spam: gộp — nếu ≥ 5 `final_error` trong 30 giây, chỉ bắn 1 toast tổng
  "n request lỗi cuối trong 30 giây gần nhất". Có công tắc tắt trong Cấu hình.

### 9.2 Tray
- Icon tray: trạng thái theo kết nối (bình thường / mất kết nối / có lỗi chưa xem);
  tooltip: `NH Logs — ● LIVE · n lỗi chưa xem`.
- Menu: Mở NH Logs · Chỉ lỗi (mở app với preset) · Tạm dừng LIVE · Mở Web UI ·
  Mở thư mục cấu hình/log của app · Thoát.

### 9.3 Deep-link sang Web UI (thay cho tích hợp Studio)
- "Mở leg trong Web UI": mở trình duyệt tới `http://127.0.0.1:8000/` (base URL cấu hình §10).
  **Giới hạn đã biết:** Web UI hiện không có deep-link tới thẳng 1 leg trong Studio qua URL
  (điều hướng nội bộ qua state) — V1 chỉ mở trang chủ Web UI; ghi rõ trong UI cạnh nút
  ("mở Web UI — tự chọn leg X trong Studio"). Không sửa Web UI để thêm deep-link (ngoài phạm vi).

### 9.4 Phím tắt
`Ctrl+F` focus ô tìm · `F5`/`Ctrl+R` tải lại · `Space` (khi bảng focus) Tạm dừng/Tiếp tục LIVE ·
`1`/`2` chuyển chế độ Request/Lượt · `Esc` đóng panel chi tiết · `Ctrl+E` xuất CSV.

---

## 10. Cấu hình & dữ liệu của app

`%APPDATA%\nh-logs\config.toml` (tạo mặc định lần đầu):
```toml
base_url = "http://127.0.0.1:8000"   # daemon NH Router
admin_token = ""                      # chỉ khi daemon đặt NH_ADMIN_TOKEN (§3.1)
theme = "auto"                        # auto | light | dark
toast_on_final_error = true
start_in_tray = false
page_size = 50
```
Nhớ thêm (không hỏi lại): vị trí/kích thước cửa sổ, chế độ xem gần nhất, preset khoảng.
Log của chính app: `%APPDATA%\nh-logs\nh-logs.log` xoay 7 ngày — chỉ ghi lỗi kết nối/API,
**không ghi nội dung log request** (đúng nguyên tắc metadata của router).

---

## 11. Theme (port tokens.css — trích giá trị chốt)

| Token | Light | Dark |
|---|---|---|
| bg | #EEF2F7 | #0B1120 |
| surface | #FFFFFF | #111C33 |
| surface-muted | #F1F5F9 | #1E293B |
| border / border-strong | #E2E8F0 / #64748B | #1E293B / #64748B |
| text / text-secondary / muted / faint | #0F172A / #334155 / #475569 / #526077 | #F1F5F9 / #CBD5E1 / #94A3B8 / #8496AE |
| accent / accent-fill / accent-soft | #2563EB / #2563EB / #EFF6FF | #60A5FA / #2563EB / #172554 |
| success | #047857 | #34D399 (fill #047857) |
| error / error-bg | #DC2626 / #FEF2F2 | #F87171 / #2A1215 |
| warning / warning-bg | #B45309 / #FFFBEB | #FCD34D / #2A1F08 |
| cache / cache-bg | #0F766E / #F0FDFA | #2DD4BF / #0B2422 |
| Loại: TEXT_TOOL / VISION / IMAGE / VIDEO (nền/chữ light) | #DBEAFE/#1D4ED8 · #EDE9FE/#6D28D9 · #FCE7F3/#BE185D · #FEF3C7/#B45309 | #172554/#93C5FD · #2E1065/#C4B5FD · #500724/#F9A8D4 · #451A03/#FCD34D |

Font: Inter; cỡ chữ theo UI-SPEC §1 (tiêu đề 20px/700, nội dung 12–13px, meta 11px).
Chuyển động: egui mặc định, không hiệu ứng trang trí; tôn trọng giảm chuyển động ở mức
"tắt animation mở panel" (panel hiện ngay).

---

## 12. Phân kỳ & tiêu chí nghiệm thu

| Mốc | Nội dung | Nghiệm thu (đo thật, không suy đoán) |
|---|---|---|
| **M1 — Spike khung + Requests** | Kết nối `/health`, A2, bảng Request + filter cơ bản + phân trang; kiểm auth | T-AUTH-1: GET logs từ app trên máy chạy daemon **không** `NH_ADMIN_TOKEN` → 200. T-AUTH-2: bật `NH_ADMIN_TOKEN` trên daemon thử nghiệm → xác định cách gửi token đúng, ghi lại vào spec. Đo RAM idle ≤ 50 MB, exe chạy không cần cài thêm gì |
| **M2 — Chi tiết + Wire** | Panel §6 (attempt, wire, diagnostics, copy), badge §7 | Đối chiếu 10 request thật (gồm ≥ 3 final_error, ≥ 2 recovered, ≥ 1 gate_blocked): badge/path/tokens/cost khớp Web UI từng dòng |
| **M3 — Lượt + Tags + Export** | Chế độ Lượt (A3/A6), tags (A7–A9), export (A10) | T-AUTH-3: POST/DELETE tag từ app → thành công (qua được CSRF) hoặc ghi rõ giới hạn và chuyển tags thành chỉ-đọc. Lượt dài ≥ 30 request nạp đợt 10 đúng |
| **M4 — Native** | SSE đầy đủ §3.4/§8, tray, toast §9, cấu hình §10, deep-link §9.3 | Ngắt daemon → app báo Mất kết nối sau 15s, tự nối lại bằng ticket mới khi daemon lên; toast chỉ bắn cho final_error; đóng cửa sổ → tray, RAM giữ nguyên |

Mỗi mốc: test đơn vị cho §7 (bảng badge — port nguyên test case từ `format-vi.ts` nếu có)
và format số/giờ; fixture JSON chụp từ API thật (đã redact) lưu trong repo app.

## 13. Rủi ro & điểm chưa verify (không được tự lấp khi code)

1. **CSRF cho POST/DELETE tags (A8/A9)** khi không có `NH_ADMIN_TOKEN`: kiểm tra
   same-origin với client không-trình-duyệt có thể khác GET — chỉ kết luận sau T-AUTH-3.
2. **Cách trích admin token** (`_extract_token`) chưa đọc tới nơi trong spec này —
   verify ở T-AUTH-2 trước khi làm ô cấu hình token.
3. `summary` của A2/A3: Web UI dùng `cache_hit_pct, total_cost_vnd` (requests) và
   `avg_cache_pct, avg_cost_per_turn_vnd` (turns) — tin theo các khóa này, nhưng phải
   assert bằng response thật ở M1; thiếu khóa thì hiện `—`, không crash.
4. SSE qua reqwest: phải xử lý stream vô hạn + keepalive của `SseHub` (đừng đặt
   read-timeout toàn cục làm đứt SSE — timeout chỉ cho REST, SSE dùng timeout riêng dài).
5. egui render bảng 50 dòng × 10 cột: dùng `egui_extras::TableBuilder` với hàng cao cố định;
   nếu cuộn giật ở máy Lenovo thật → chuyển vùng bảng sang vẽ tay (đã dự phòng trong M2).
6. Font tiếng Việt: Inter đủ dấu; ký hiệu `✕ ⛔ ⚠ → ·` phải kiểm glyph thực tế —
   thiếu glyph thì thay bằng chữ/vẽ vector, không để ô vuông.

## 14. Quyết định cần chủ dự án chốt trước khi code

> **ĐÃ CHỐT 2026-12-07:** chủ dự án duyệt toàn bộ theo đề xuất của spec
> ("Chốt hết theo đề xuất, bắt đầu M1 spike"). Các quyết định dưới đây là quyết định chính thức.

| # | Quyết định | Đề xuất của spec | Trạng thái |
|---|---|---|---|
| D1 | Tên app / repo | `nh-logs` (repo riêng, ngoài repo `nh-router`) | CHỐT 2026-12-07 |
| D2 | Framework | egui/eframe (§2) | CHỐT 2026-12-07 |
| D3 | Chi tiết request: panel trượt phải hay cửa sổ riêng | Panel phải ~640px trong cùng cửa sổ | CHỐT 2026-12-07 |
| D4 | V1 có chế độ Lượt ngay, hay Requests trước (Lượt sang M3) | Requests trước, Lượt ở M3 như §12 | CHỐT 2026-12-07 |
| D5 | Toast lỗi: bật mặc định? | Bật, chỉ `final_error`, có gộp chống spam (§9.1) | CHỐT 2026-12-07 |
| D6 | Tags: nếu T-AUTH-3 fail (CSRF chặn ghi) | Chấp nhận V1 tags chỉ-đọc, ghi vào spec, không hack vòng qua backend | CHỐT 2026-12-07 |
| D7 | Theme mặc định | `auto` theo Windows, có chọn tay Light/Dark | CHỐT 2026-12-07 |

---
*Hết spec. §14 đã chốt 2026-12-07 — code M1 bắt đầu từ đây.*
