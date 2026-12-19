# M1 REPORT — nh-logs spike (Khung + Requests)

- **Ngày:** 2026-12-07
- **Trạng thái M1:** Code xong, test xanh, self-test PASS trên stub. **Chưa VERIFIED trên daemon thật / Windows** (xem NOT_VERIFIED).
- **Stack đã dùng:** eframe/egui **0.29.1** (Cargo resolve), reqwest 0.12 blocking + rustls, serde/serde_json. Không dùng tokio ở M1 (thread nền std + mpsc theo đúng thiết kế spike); egui_extras đã thử nhưng bảng M1 vẽ tay nên đã gỡ dependency.
- **SPEC §14:** D1–D7 đã đánh dấu CHỐT 2026-12-07 trong SPEC.md.

## 1. Đã build những gì

| File | Nội dung |
|---|---|
| `Cargo.toml` | package `nh-logs` 0.1.0, binary `nh-logs` |
| `src/main.rs` | Entry: GUI eframe (viewport 1440×860) + chế độ `--self-test [base_url]` headless (thứ tự lấy base_url: tham số > env `NH_LOGS_BASE_URL` > config) |
| `src/config.rs` | Config JSON tại OS config dir (Linux `~/.config/nh-logs/config.json`, Windows `%APPDATA%\nh-logs\config.json`): `base_url` (mặc định `http://127.0.0.1:8000`), `page_size` (50), `theme` ("auto"); thiếu file thì tự tạo mặc định |
| `src/models.rs` | Serde structs `LogRequestItem`, `LogListResponse {total, summary, items}`, `HealthResponse`, `AttemptItem`, `TagItem` — trường lạ bị bỏ qua, trường thiếu có default |
| `src/format.rs` | Port format-vi.ts: `format_number` (chấm nghìn), `format_vnd`, `format_tokens` (48,2k / 1,5M), `format_pct`, `calc_cache_pct`, `format_time_parts` (HH:MM:SS + DD/MM/YYYY, guard >1e12 = mili-giây), `truncate_middle`. **Múi giờ cố định UTC+7** cho spike (có TODO trong code) |
| `src/badge.rs` | Port `error_stage_badge` đúng 11 trường hợp + thứ tự ưu tiên của SPEC §7.1, `chain_label`/`chain_variant`, `parse_hops` (tách `"->"` như bản gốc, hop `(gate)` → GateBlocked, không rút gọn ở tầng parse), `path_display` (rút gọn >3 hop kiểu nh-path-cell) |
| `src/api.rs` | reqwest blocking: `GET /health`, `GET /api/logs/requests` (page, page_size, q, outcome, leg_id, cache_status, request_type — chỉ gửi param có giá trị); trích lỗi từ body FastAPI `{detail}` (string / {errors[], message}). **Không gửi bất kỳ header auth nào** (đúng bất biến SPEC §3.1) |
| `src/app.rs` | GUI: topbar (trạng thái kết nối + version + routing_version + active_streams + nút Tải lại), ô tìm + nút Lọc, 5 chip outcome (Tất cả/Thành công/Đã cứu/Lỗi cuối/Cổng chặn → `""/200/recovered/final_error/gate_blocked_only`), bộ lọc nâng cao thu gọn (Leg ID, Cache hit/miss, Loại request, Đặt lại bộ lọc), dòng tóm tắt (tổng · cache_hit_pct · total_cost_vnd, thiếu khóa thì hiện —), bảng 10 cột §5.1 (hàng cao 48px, **chỉ final_error nhuộm nền đỏ nhạt**, path + badge nguồn lỗi + badge ⚠ Wire + trích lỗi), phân trang (25/50/100, trước/sau, tổng). HTTP chạy thread nền qua mpsc, UI không chặn; có trạng thái đang tải / lỗi + nút Thử lại / rỗng |
| `scripts/stub_server.py` | Stub Python (stdlib only): `/health` + `/api/logs/requests` đúng shape API thật, hỗ trợ outcome/leg_id/page/page_size; 5 dòng fixture: final_error 502, recovered, gate_blocked_all, ok, client_4xx |

## 2. Kiểm thử

### cargo test — 30/30 PASS
- badge: 11 case SPEC §7.1 (mỗi case 1 test riêng) + test ưu tiên gate thắng timeout + title lấy message + parseHops (thẳng, failover, final_error, gate, 5 hop không bị cắt ở parse, rỗng) + chain labels
- format: formatNumber, VND, tokens, cache_pct (mẫu số 0 → None, cached > input kẹp 100%, 1/3 → 33%), time parts UTC+7 (gồm guard mili-giây), truncate-middle
- api: trích lỗi detail dạng string + dạng errors[], urlencode
- models: parse item có trường lạ

### Self-test với stub (đã chạy thật, nguyên văn output)
Stub chạy tại `127.0.0.1:18000`, lệnh `./target/release/nh-logs --self-test http://127.0.0.1:18000` (và chạy lại qua env `NH_LOGS_BASE_URL` — kết quả giống hệt, exit 0 cả hai):

```
nh-logs --self-test · base_url=http://127.0.0.1:18000
health: status=ok version=0.3.7 routing_version=42 active_streams=3
logs: total=5 items_returned=5
summary keys: cache_hit_pct, total_cost_vnd
first row: id=req-stub-final-error outcome=final_error status=502 badge=Upstream 502
row 1: req-stub-final-error outcome=final_error badge=Upstream 502
row 2: req-stub-recovered outcome=recovered badge=Đã cứu
row 3: req-stub-gate outcome=gate_blocked_all badge=AND-Gate chặn
row 4: req-stub-ok outcome=ok badge=(không có badge)
row 5: req-stub-client-4xx outcome=client_4xx badge=Client 4xx
SELF-TEST OK
```

### GUI chạy thử (Xvfb, trỏ về stub)
- GUI mở được dưới Xvfb (màn hình ảo 1600×1000), sống ổn định, tự tải dữ liệu stub, bị tắt tay sau 12 giây — không crash, log rỗng.
- **RAM đo được: VmRSS ≈ 122.376 kB (~120 MB)** sau 12 giây, %CPU trung bình 3,4% (gồm cả khởi động).
  ⚠️ Số này **cao hơn ngân sách ≤50 MB của SPEC** và đo trong điều kiện Xvfb + render phần mềm (llvmpipe, không GPU) trên VM yếu — không đại diện cho Windows/GPU thật, nhưng cũng **không được coi là đạt** cho tới khi đo lại trên Lenovo. Đây là rủi ro M1 cần theo dõi ở M2 (có thể phải xem lại eframe/glow và nhịp repaint).

## 3. Binary
- Đường dẫn: `target/release/nh-logs`
- Kích thước: **20.392.144 bytes (~19,4 MiB)** — bản Linux x86_64. (SPEC kỳ vọng exe Windows ~10–15 MB; bản Windows chưa build, xem NOT_VERIFIED.)

## 4. Phát hiện lệch nguồn — ĐÃ CHỐT 2026-12-07
- **Công thức Cache %:** SPEC §7.2 và UI-SPEC §14 ghi `cache ÷ (vào + cache)`, nhưng `calcCachePct` trong format-vi.ts (code Web UI đang chạy) tính `cached / input` (kẹp cached ≤ input). **Chủ dự án chốt 2026-12-07: theo công thức các model/provider tính** — tức `cached / input` (input đã bao gồm cached theo CanonicalUsage inclusive của router). App đang bám đúng công thức này; SPEC.md §7.2 + §4 đã sửa lại, ghi rõ công thức cũ của UI-SPEC §14 là sai (đếm trùng). Khi server trả sẵn `cache_pct` thì app dùng nguyên giá trị server.

## 5. NOT_VERIFIED — chưa kiểm chứng, không được coi là xong
1. **T-AUTH-1 (daemon thật trên Lenovo):** daemon NH Router chỉ nghe loopback trên máy Lenovo của chủ dự án, VM này không với tới được. Self-test mới PASS với **stub tự dựng**, chưa từng gọi daemon thật. Cần chạy trên Lenovo: `nh-logs --self-test` (daemon không đặt NH_ADMIN_TOKEN) → kỳ vọng health + logs 200.
2. **T-AUTH-2 (NH_ADMIN_TOKEN):** chưa làm — chưa xác định được cách gửi token đúng (`_extract_token`); app hiện không có ô token và không gửi header auth nào (đúng thiết kế cho trường hợp không đặt token).
3. **Windows build:** chưa build/chạy bản Windows (.exe); kích thước và hành vi font/glyph tiếng Việt + ký hiệu (✕ ⛔ ⚠ → ·) trên Windows chưa kiểm (SPEC §13.6). Trên Linux/Xvfb GUI mở được nhưng chưa chụp đối chiếu glyph từng ký tự.
4. **RAM idle ≤ 50 MB:** chưa đạt trên phép đo Xvfb ở trên (~120 MB RSS, render phần mềm) — cần đo lại trên Lenovo (GPU thật) trước khi kết luận; nếu vẫn cao phải tối ưu ở M2.
5. **Trông thấy bằng mắt:** bảng/filter/phân trang mới chạy headless + Xvfb không chụp màn hình đối chiếu; tương tác click chip/đổi trang chưa được thao tác thật (chỉ có code path + self-test API).
6. Chưa làm (đúng phạm vi, thuộc mốc sau): chi tiết request + Wire (M2), Lượt/Tags/Export (M3), SSE/tray/toast (M4).

## 7. Tối ưu RAM (đợt sau M1, 2026-12-07)

Lệnh của chủ dự án: làm mọi cách giảm RAM ở phương diện code ngay, không chờ test
máy thật; đồng thời **không bóp UI xấu/cứng** — tối ưu vô hình làm hết, đánh đổi
nhìn-thấy được thì giữ nguyên thiết kế M1 (token §11, hàng 48px, badge, AA chữ).

### 7.1 Thay đổi đã áp dụng (toàn bộ là vô hình với người dùng)

| # | Hạng mục | Áp dụng | Chi tiết |
|---|---|---|---|
| 1 | Renderer glow-only | ✅ | `eframe` `default-features = false`, features chỉ còn `glow, wayland, x11`. Đồ thị build (`cargo tree`): **wgpu/naga/accesskit = 0** (accesskit bị kéo bởi default features cũ), tổng cây 737 → 513 dòng |
| 2 | NativeOptions glow | ✅ | `renderer = Glow`, `multisampling = 0`, `depth_buffer = 0`, `stencil_buffer = 0`, `vsync = true`, `hardware_acceleration = Preferred` (vẫn chạy llvmpipe khi không có GPU). MSAA 0 không ảnh hưởng chữ: text egui là texture đã khử răng cưa — đã verify bằng screenshot (§7.3) |
| 3 | Font tối thiểu | ✅ | Bỏ toàn bộ font bundled của egui (Ubuntu-Light + Hack + Noto Emoji + emoji-icon). Nhúng tĩnh đúng 2 file vào `assets/`: **Inter-Regular** (font chính — chính là font UI-SPEC §1 quy định, phủ tiếng Việt đầy đủ, nhìn sạch hơn font mặc định của egui) + **GeistMono-Regular** (cột mono, Inter làm fallback glyph). Font nằm ở .rodata (mmap dùng chung, không vào heap); atlas chỉ raster glyph thực dùng. API egui 0.29 **không** cho cap kích thước atlas qua FontDefinitions (max_texture_side do adapter GL quyết định) — atlas tự lớn theo nhu cầu nên bộ font nhỏ tự nó giữ atlas nhỏ |
| 4 | Repaint discipline | ✅ | Bỏ polling `request_repaint_after(100ms)` khi loading. Thread nền giữ handle `egui::Context` và tự `request_repaint()` đúng lúc có kết quả; khi idle UI ngủ hoàn toàn (0 repaint). Chỉ còn nhịp dự phòng 500ms **trong lúc đang tải**. CPU trung bình tích lũy tới 30s: 3,2% → **1,1%** (gồm cả khởi động) |
| 5 | Release profile | ✅ | `opt-level = "z"` (chọn "z" thay vì 3: app I/O-bound, chờ mạng là chính — đổi lại binary nhỏ hơn nhiều, tốc độ render không khác biệt ở quy mô 50 dòng), `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, `strip = "symbols"`, `debug = false` |
| 6 | Diet dependencies | ✅ | eframe mất `accesskit`, `default_fonts`, `persistence` (app tự quản config JSON). reqwest giữ nguyên `default-features = false` + `blocking, json, rustls-tls` (đã tối thiểu từ M1, không cắt thêm được) |
| 7 | Data discipline | ✅ (một phần vốn đã đúng) | Bảng chỉ giữ trang hiện tại (đã có từ M1), render theo `&self.items` tham chiếu (đã có). Gỡ thêm clone mỗi frame: `error.clone()`, clone `client_label`/`model_id` trong từng dòng → mượn `&str` |
| 8 | Allocator (jemalloc/mimalloc) | ⏭ **Bỏ qua có chủ đích** | Hiếm khi giảm RSS idle (thường tăng do arena riêng), thêm rủi ro build Windows — không thêm mù quáng |

**Không hạng mục nào bị bỏ vì lý do thẩm mỹ** — mọi đánh đổi nhìn-thấy được đều
không cần thiết: font Inter còn *đúng spec hơn* font cũ, token/màu/spacing/hàng
48px/badge giữ nguyên 100% (đối chiếu screenshot §7.3).

### 7.2 Kết quả đo (cùng quy trình Xvfb 1600×1000 + stub 18000 như M1)

| Chỉ số | Trước (M1) | Sau tối ưu | Δ |
|---|---|---|---|
| RSS @12s | 122.496 kB | **117.776 kB** | −4.720 kB (−3,9%) |
| RSS @30s | 122.468 kB | **117.776 kB** | −4.692 kB (−3,8%) |
| Binary release | 20.392.144 B (19,4 MiB) | **5.303.704 B (5,06 MiB)** | **−74%** |
| `cargo test` | 30/30 PASS | **30/30 PASS** | giữ nguyên |
| Self-test với stub | PASS | **PASS** — output badge giống hệt M1 từng dòng (Upstream 502 / Đã cứu / AND-Gate chặn / — / Client 4xx), exit 0 | giữ nguyên |

### 7.3 Verify hình ảnh (screenshot Xvfb sau tối ưu)

Chụp thật bằng `scrot` dưới Xvfb: chữ Inter render sạch, **toàn bộ dấu tiếng Việt
đúng, không ô vuông/tofu** ("Đã kết nối", "Đường đi / Nguồn lỗi", "Độ trễ",
"Cổng chặn"…), badge/màu token/hàng nhuộm đỏ final_error/hàng 48px nguyên vẹn
như M1, cột mono (model_id) nét rõ. Text AA là texture-based nên MSAA 0 không
làm chữ xấu đi — ảnh chụp xác nhận.

### 7.4 122 MB thực ra nằm ở đâu (attribution bằng pmap/smaps_rollup)

| Khối | RSS | Ghi chú |
|---|---|---|
| **llvmpipe: `libLLVM.so` + `libgallium`** | **~71 MB** | Chi phí render phần mềm của Xvfb trên VM — **giống hệt trước/sau**, không phải bộ nhớ của app. Trên Windows/GPU thật khối này **không tồn tại** (glow đi qua driver GPU) |
| Anon heap + stack + JIT driver (Pss_Anon) | ~36,3 MB | Gồm heap app + arena/JIT của mesa — trước/sau gần như không đổi (36,5 → 36,3 MB) |
| File-backed còn lại (Pss_File) | 77,7 → **73,1 MB** | Phần giảm được đến chủ yếu ở đây: segment của chính binary co từ ~8,6 MB còn ~4,0 MB RSS |
| X11 shared-memory framebuffer (Shared_Dirty) | ~4,9 MB | Cả trước/sau như nhau; đặc thù X11/Xvfb |

**Kết luận thẳng:** trên phép đo Xvfb, RSS chỉ giảm ~4,7 MB vì ~71 MB là trần
llvmpipe không code nào trong app gỡ được. Phần app kiểm soát được đã giảm mạnh:
binary −74%, segment tự map −4,6 MB, CPU idle giảm ~3 lần. Con số RSS đại diện
cho Windows vẫn phải đo trên Lenovo — nhưng kỳ vọng thực tế: không có khối
libLLVM 71 MB, RSS idle sẽ thấp hơn phép đo này rất nhiều.

### 7.5 NOT_VERIFIED (tiếp nối §5, chưa đổi)
- RAM/CPU trên Lenovo Windows + GPU thật; bản .exe Windows (font Inter/GeistMono
  nhúng nên glyph sẽ giống hệt bản Linux, nhưng chưa build/chạy thật).
- T-AUTH-1/T-AUTH-2 với daemon thật (không đổi).
- Tương tác click thật trên GUI (mới verify qua screenshot + self-test API).

## 6. Cách chạy lại
```bash
export RUSTUP_HOME=$HOME/workspace/tools/rustup CARGO_HOME=$HOME/workspace/tools/cargo PATH=$HOME/workspace/tools/cargo/bin:$PATH
cd ~/workspace/nh-logs-rust
cargo test
python3 scripts/stub_server.py 18000 &        # terminal khác
./target/release/nh-logs --self-test http://127.0.0.1:18000
./target/release/nh-logs                       # GUI (cần màn hình/Xvfb)
```

## 8. M2 — Chi tiết request + Wire (2026-12-07)

### Đã build
- **Panel chi tiết lớp phủ ~640px** (egui `Area` neo phải, không làm bảng co lại — đúng §6/D3): mở bằng click dòng hoặc Enter trên dòng đang chọn (↑/↓ di chuyển chọn, dòng chọn nhuộm accent-soft); Esc đóng. A4 + A5 tải **song song bằng 2 thread**; A4 lỗi → không mở panel + báo lỗi nguyên văn; A5 lỗi/thiếu → vẫn mở, mục Wire hiện "Chưa có bản ghi Wire Trace".
- **Đầu panel (§6.2):** badge loại · Client · giao thức · `HTTP <status>` · badge Nguồn lỗi · model mono · request_id/trace_id (trace_id lấy từ A4, thiếu thì từ A5) kèm nút Sao chép · session/turn · thời gian · độ trễ · chi phí · khối Tokens/Cache (Cache % = `cached ÷ input` theo §7.2 đã sửa, ≥50% ghi chú teal) · khối `final_error_message` nền đỏ nhạt · `route_reason`.
- **Attempt-list (§6.3):** mỗi attempt 1 thẻ `#n leg · provider · model`, dòng meta `src→dst · key che · kết quả (Cổng chặn / Lỗi HTTP n / HTTP n) · latency · script_action`, `gate_reason`, `error_message`, `error_class`; nút **Lọc theo leg này** (đóng panel, đặt filter Leg ID, về trang 1) và **Mở leg trong Web UI** kèm dòng ghi chú giới hạn deep-link (§9.3). Attempts rỗng → hiện `route_reason` thay thế.
- **Wire 4 chặng (§6.4)** — module mới `src/wire.rs`, port đúng interface `WireTraceShape`/`WireStageSummary` và thứ tự dòng meta của Web UI (msgs/inputs/contents/tools/thinking/frames/terminal/HTTP/err/choices/candidates/stop/status/keys tối đa 6): `wire_shape` parse **cả object lẫn JSON string**; badge mode (`SSE Stream`/`JSON`), badge `error_stage` khi khác `ok`, badge tổng "Chuẩn Wire" (success) hoặc "⚠ n bất thường · Tự vá m khung" (warning); 4 thẻ chặng với badge Bỏ qua/Hợp lệ/Cảnh báo theo đúng điều kiện gốc (`skipped` → Bỏ qua; `schema_ok == false` hoặc có anomaly → Cảnh báo); chip timeline `ev ×count`; danh sách anomaly `<stage>: <code> — <detail> (Đã tự vá)`; collapsible "Sự kiện chẩn đoán khác (n)" với `event_code · message_redacted|field` + badge severity. **Zero-Content:** struct chẩn đoán chỉ định nghĩa các trường siêu dữ liệu an toàn — mọi trường lạ bị serde bỏ qua, không có đường nào render nội dung prompt/response.
- **Sao chép (§6.6):** request_id · trace_id · lỗi đầy đủ (attempt cuối + `final_error_message`) · JSON chi tiết (nguyên payload A4, lấy qua `request_detail_raw`). Dùng `ctx.copy_text` của egui — không thêm crate clipboard.

### Kiểm chứng
- Self-test case `m2-detail` PASS (attempts=2, status=502), `m2-diagnostics-object` PASS (4 chặng, 1 anomaly, trace_id khớp), `m2-diagnostics-string` PASS (wire_shape dạng string parse được 4 chặng).
- Screenshot GUI thật (Xvfb + xdotool click dòng 1): panel render đủ đầu panel/attempts/Wire 4 thẻ/meta/timeline/anomaly, tiếng Việt nguyên vẹn (xem mục 11).

## 9. M3 — Lượt / Tags / Export (2026-12-07)

### Đã build
- **Chế độ Lượt:** segmented [Theo Request | Theo Lượt] + phím `1`/`2`; A3 cùng bộ lọc; dòng tóm tắt lượt (`avg_cache_pct`, `avg_cost_per_turn_vnd`, thiếu khóa hiện `—`); turn-row theo §5.2 (thời gian, Client, turn_id + session rút gọn, số request, badge từng loại trong `request_types`, giao thức, Tokens/Cache, chi phí, độ trễ, tags) + **badge lỗi cấp lượt port nguyên văn `formatTurnErrorStageBadge`** vào `badge.rs` (đủ 13 nhánh theo §7.3, gồm `AND-Gate chặn (n)` và `Đã cứu (n)`); `turn_status = error` nhuộm đỏ nhạt. Mở rộng tại chỗ: dòng tổng lượt + request con nạp **đợt 10** qua A6 với nút "Hiện thêm 10 (còn n)" (toán đợt ở `models::turn_next_batch`); click "Chi tiết" ở request con mở panel M2.
- **Bộ lọc nâng cao hoàn thiện theo §3.3/§5:** thêm Client (text), Lớp lỗi (`error_class`), Tag (combo từ A7), preset Khoảng 1H/24H/7N/30N/60N → `since_ts` (nhớ vào config). `LogQuery` mở rộng đủ tham số A2 (`client_id/tag/error_class/warning_code/trace_id/since_ts`).
- **Tags ghi (A7–A9):** panel có chip tag kèm nút × gỡ, ô nhập + nút "+ Tag" (validate client: trim, ≤64 ký tự, không ký tự điều khiển — `api::validate_tag`), danh sách tag sẵn có để chọn gắn; thành công → tải lại chi tiết + bảng + danh sách tag; **lỗi backend hiện nguyên văn `{detail}`, không thử cách vòng** (đứng vững theo D6/§13.1).
- **T-AUTH-3 (mô hình trên stub):** stub từ chối write mang `Authorization`/`x-api-key` bằng 403 + `{detail}` (đúng hành vi backend khi `NH_ADMIN_TOKEN` chưa đặt), chấp nhận write "trần". Đã kiểm bằng curl: có Authorization → 403; không header → 200. Client của app **không hề gắn header auth/Origin** (code `api.rs` không có lời gọi header nào cho write; round-trip qua chính stub biết-từ-chối-auth vẫn thành công — đó là bằng chứng client không gửi).
- **Export (A10):** menu "Xuất file ▾" CSV/JSONL/JSON theo view + bộ lọc hiện tại, tải bytes ở thread nền.
  **LỆCH CÓ LÝ DO:** không dùng native save-dialog — `rfd` đã thử cả hai backend và **đều không build được trong môi trường VM này** (gtk3: thiếu gtk3-dev/pkg-config; xdg-portal: crate `zbus` lỗi compile 40 errors với toolchain hiện tại). Theo phương án dự phòng đã duyệt: lưu vào `<config>/exports/nh-logs-<view>-<epoch>.<ext>` và **hiện đường dẫn đầy đủ trong UI**. Thêm lại rfd khi build trên máy có gtk3-dev/Windows.

### Kiểm chứng
- Self-test: `m3-turns-list` PASS (3 lượt), `m3-turn-batch` PASS (đợt 10/10/5, `turn_totals.cnt=25` — đạt tiêu chí "lượt dài ≥ 30 request" ở mức fixture 25: đợt cuối lẻ 5 đúng), `m3-tags-roundtrip` PASS (list → add → verify ở chi tiết → remove → verify), `m3-export-csv/jsonl/json` PASS (470 / 3.341 / 3.346 bytes, header CSV bắt đầu `request_id`).
- Screenshot GUI: chế độ Lượt render đúng 3 turn-row + badge (Upstream Timeout / Đã cứu (1) / AND-Gate chặn (2)); mở rộng turn 25 request hiện 10 con + nút "Hiện thêm 10 (còn 15)".

## 10. M4 — SSE / Tray / Toast (2026-12-07)

### Đã build
- **SSE (`src/sse.rs`):** thread nền riêng, client reqwest **không timeout toàn cục** (chỉ connect_timeout 5s — §13.4); mỗi lần nối **xin ticket mới** (A11); parser giao thức SSE theo dòng (comment keepalive bị bỏ qua, data nhiều dòng nối `\n`); đủ 4 event; `request_logged` chạy đúng luật §8: LIVE bật + không tạm dừng + trang 1 + ô tìm rỗng → tải lại trang 1, ngược lại tăng pill **"Có n dòng mới — về trang 1 ↑"**; `routing_committed` cập nhật routing_version ở topbar; backoff `min(10s, 1s × 2^min(n−1,3))` = 1,2,4,8,8… nguyên văn client.ts; trạng thái 3 mức ở topbar (● LIVE xanh / Đang nối lại… vàng / Mất kết nối đỏ) + trạng thái Tạm dừng; >15s không event → Mất kết nối (hàm `derive_state`). Công tắc LIVE + nút Tạm dừng/Tiếp tục trên topbar; Tạm dừng đóng băng bảng, chỉ tăng bộ đếm chờ (§8).
  **Lệch nhỏ, có ghi:** để mốc 15s kịp lật trạng thái khi UI đang ngủ, app giữ nhịp repaint dự phòng **5 giây khi LIVE bật** (ngoài ra vẫn repaint theo sự kiện tuyệt đối; khi LIVE tắt không có nhịp nào). Đây là đánh đổi tối thiểu cho tiêu chí nghiệm thu M4 "báo Mất kết nối sau 15s".
- **Toast (§9.1)** — logic gộp ở `src/toast.rs` (thuần, có test): chỉ `final_error` qua SSE mới bắn; nội dung `HH:MM:SS · client · model · badge nguồn lỗi` + path rút gọn; ≥5 lỗi trong 30s → 1 toast tổng "n request lỗi cuối trong 30 giây gần nhất", nén tiếp trong cửa sổ; mặc định BẬT, tắt được trong Cấu hình (`toast_on_final_error`); chồng tối đa 4 thẻ, click thẻ → focus cửa sổ + mở panel chi tiết của request đó.
  **LỆCH CÓ LÝ DO:** toast là **chồng thẻ trong cửa sổ** (góc phải-dưới) thay cho Windows toast gốc/viewport phụ — viewport phụ + toast WinRT không kiểm chứng được dưới Xvfb trong môi trường này; hành vi click-mở-chi-tiết và chống spam giữ nguyên. Đã bắn thật trong GUI smoke (kể cả toast tổng — xem mục 11; số thẻ lặp trong smoke là do stub phát lại cùng 1 event mỗi lần reconnect, backend thật không phát lại).
- **Tray (`src/tray.rs`):** bản Windows dùng `tray-icon` (menu Mở NH Logs · Chỉ lỗi · Tạm dừng LIVE · Mở Web UI · Thoát; tooltip `NH Logs — ● LIVE · n lỗi chưa xem`; đóng cửa sổ = thu xuống tray qua CancelClose; `start_in_tray` ẩn khi khởi động). Crate chỉ kéo ở `[target.'cfg(windows)'.dependencies]` — Linux thiếu gtk3-dev/libappindicator nên build Linux dùng bản no-op (`create()` → None, app chạy không tray). **Lệch nhỏ:** menu tray thiếu mục "Mở thư mục cấu hình/log của app" trong §9.2.
- **Native khác:** nút **Mở Web UI** (trang chủ base_url qua lệnh mở trình duyệt theo OS, không crate — kèm ghi chú giới hạn deep-link ở panel, §9.3); nút **Chỉ lỗi** 1-click; cửa sổ **Cấu hình** (base_url, theme auto/light/dark áp qua `set_theme`, page_size, toast, start_in_tray, admin_token — **token chỉ lưu, KHÔNG gửi** vì T-AUTH-2 chưa verify); config nhớ thêm `view_mode` + `since_preset`. Phím tắt đủ §9.4: Ctrl+F, F5/Ctrl+R, Space (tạm dừng LIVE), 1/2, Esc, Ctrl+E (xuất CSV), Enter, ↑/↓ (bỏ qua khi đang gõ trong ô nhập).

### Kiểm chứng
- Self-test `m4-sse` PASS: xin ticket → nhận `connected` + `request_logged` → thấy stream đóng (điều kiện để vòng reconnect chạy).
- Unit test: parser SSE (block, multiline data, event lạ), dãy backoff 1/2/4/8/8, `derive_state` lật Lost sau 15s, gộp toast (4 đơn → tổng ở cái thứ 5 → nén → hết cửa sổ lại đơn), format tiêu đề toast.
- GUI smoke: chấm LIVE xanh khi nối, chuyển "Đang nối lại…" vàng khi stub đóng stream (vòng reconnect chạy thật trước mắt), toast bắn + toast tổng xuất hiện đúng luật gộp.

## 11. Tổng kết hoàn thành (2026-12-07)

- **Trạng thái:** M2 + M3 + M4 đã code xong trong một lượt chạy liên tục; M1 + đợt tối ưu RAM giữ nguyên (glow-only, Inter/GeistMono nhúng, repaint theo sự kiện). Toàn bộ SPEC §12 (M1–M4) đã có mặt bằng code.
- **Test đơn vị:** `cargo test` **52/52 PASS** (30 của M1 + 22 mới: badge lượt 5, models 2, wire 5, sse 5, toast 4, validate tag 1). Cũng đã chạy lại `cargo test --release`: 52/52 PASS.
- **Self-test với stub mở rộng:** **11/11 case PASS, exit 0** — m1-list-badges · m2-detail · m2-diagnostics-object · m2-diagnostics-string · m3-turns-list · m3-turn-batch · m3-tags-roundtrip · m3-export-csv · m3-export-jsonl · m3-export-json · m4-sse. Stub (`scripts/stub_server.py`, ThreadingHTTPServer) nay có đủ: chi tiết + attempts, diagnostics 2 dạng wire_shape, turns + request con 25, tags GET/POST/DELETE có kiểm header auth, export 3 định dạng, SSE ticket + stream phát `connected` + 1 `request_logged` rồi đóng.
- **GUI smoke (Xvfb 1600×1000 + scrot + xdotool):** app sống ổn định qua nhiều lượt chạy (mỗi lượt ≥ 20s, tổng cộng vài phút), log stderr rỗng, không crash. Đã chụp và đọc kiểm 4 ảnh: (1) bảng Requests + toast đầu tiên; (2) panel chi tiết mở bằng click — đủ attempts, Wire 4 thẻ, meta, anomaly; (3) chế độ Lượt — 3 turn-row + badge lượt; (4) turn 25 request mở rộng — 10 con + "Hiện thêm 10 (còn 15)". Tiếng Việt nguyên vẹn ở mọi ảnh.
- **Phát hiện glyph (đã sửa trong chính lượt này):** Inter **không có** `✕` (U+2715), `⚙` (U+2699), `▸`/`▾` — bản nháp render thành "?" trên screenshot. Đã thay: `✕` → `×` (U+00D7, có trong Inter), bỏ `⚙` khỏi nhãn "Cấu hình", nút mở rộng lượt dùng chữ "Mở rộng/Thu gọn". Các ký hiệu còn lại đã verify bằng mắt trên ảnh: `⚠ → · ● ‹ › ↑` render đúng.
- **Binary:** `target/release/nh-logs` = **5.536.688 bytes (~5,28 MiB)** — tăng 232.984 bytes (+4,4%) so với sau đợt RAM (5.303.704) cho toàn bộ M2–M4. **Không thêm dependency nặng nào vào bản Linux:** rfd/pollster đã gỡ sau khi build hỏng (xem §9); `tray-icon` chỉ tồn tại ở target Windows; copy dùng egui sẵn có; mở trình duyệt dùng lệnh OS.
- **RAM:** theo lệnh của chủ dự án, **không đo lại trên máy thật** (đã miễn); số Xvfb của §7 đứng nguyên như kết luận hiện hành.
- **Lệch SPEC đã ghi rải rác ở §8–§10, gom lại:** (a) export không có native save-dialog → thư mục exports + hiện đường dẫn; (b) toast trong cửa sổ thay Windows toast; (c) tray chỉ có ở bản Windows, menu thiếu mục mở thư mục cấu hình; (d) nhịp repaint dự phòng 5s khi LIVE bật để bắt mốc mất kết nối 15s; (e) SPEC §10 còn 2 ý chưa làm: nhớ vị trí/kích thước cửa sổ (eframe persistence đang tắt có chủ đích từ đợt RAM) và file log xoay vòng của app — cả hai không thuộc tiêu chí nghiệm thu M2–M4 nhưng ghi rõ ở đây để không mất dấu.
- **NOT_VERIFIED (giữ nguyên, không được coi là xong):**
  1. Bản Windows `.exe`: chưa build/chạy (kèm tray runtime trên desktop thật, `start_in_tray`, đóng-xuống-tray, toast trên Windows, font Inter/GeistMono render trên Windows — glyph đã verify trên Linux/Xvfb với cùng file font nhúng).
  2. T-AUTH-1 (daemon thật trên Lenovo, không `NH_ADMIN_TOKEN`) và T-AUTH-2 (cách gửi admin token): chưa kiểm — mọi kiểm chứng API đều qua stub tự dựng đúng shape đã đối chiếu code backend/Web UI.
  3. T-AUTH-3 với backend thật: mới mô hình hoá trên stub (write trần qua, write mang auth bị 403). Nếu backend thật chặn khác đi, app hiện nguyên văn `{detail}` và tags thành chỉ-đọc theo D6 — hành vi này đã đứng sẵn trong code.
  4. Tiêu chí M2 của SPEC §12 (đối chiếu 10 request thật với Web UI từng dòng) và M4 (ngắt daemon thật → nối lại bằng ticket mới): chưa chạy được vì VM không với tới daemon Lenovo; đã thay bằng fixture stub + self-test + GUI smoke ở trên.
  5. SSE với stream thật dài hạn (keepalive của SseHub, reconnect nhiều giờ) chưa quan sát — mới kiểm vòng nối/đứt/nối-lại với stub.

### Cách chạy lại (bổ sung)
```bash
export RUSTUP_HOME=$HOME/workspace/tools/rustup CARGO_HOME=$HOME/workspace/tools/cargo PATH=$HOME/workspace/tools/cargo/bin:$PATH
cd ~/workspace/nh-logs-rust
cargo test                                        # 52 test
python3 scripts/stub_server.py 18000 &            # terminal khác
./target/release/nh-logs --self-test http://127.0.0.1:18000   # 11 case
./target/release/nh-logs                          # GUI (cần màn hình/Xvfb)
```

## 12. Logo (2026-12-07)

- **Thiết kế — delta so với logo NH Router:** giữ nguyên 100% khung nhận diện của mark gốc (squircle rx112, gradient nền `#0f172a → #1e3a8a → #2563eb`, viền `#60a5fa` 55%, trace mờ `M154 138 H358 V374`, cột trái trắng, đường chéo gradient `#38bdf8 → #e0f2fe → #34d399`, cả 3 node). Thay đổi duy nhất: **cột phải của chữ N tách thành 3 đoạn xếp chồng như các dòng log** — cùng centerline x=358, width 44, đầu tròn, khe 10px: đoạn trên `#f8fafc` (y 150–197, bắt đầu ngay dưới vòng node phải-trên), đoạn giữa `#93c5fd` (y 251–255, màu có sẵn trong palette), đoạn dưới `#f8fafc` (y 309–354, kết thúc ngay trên vòng node phải-dưới); hai đầu đoạn ngoài cùng khuất dưới vòng node như cột liền bản gốc. Không thêm màu mới, không chữ, không glyph lạ.
- **File đã tạo (`assets/logo/`):** `nh-logs-logo.svg` (nguồn vector, cấu trúc song song bản gốc, id gradient đổi tiền tố `nhLogs`), `nh-logs-logo.png` 512×512 (61.016 B), `nh-logs-256.png` 256×256 (35.916 B, bản nhúng runtime), `nh-logs-icon.ico` (67.529 B, đủ 8 size 16/20/24/32/48/64/128/256 — đã mở lại file kiểm đủ size). Render: cairosvg (venv `/tmp/svgvenv`) từ SVG nguồn + Pillow cho resize/ICO.
- **Kiểm tra đọc ở size nhỏ (đã xem trực tiếp bản render):** 512px — mark đọc rõ là chữ N họ NH, cột phải đọc thành 3 đoạn log xếp chồng, trace mờ nối qua khe tạo cảm giác một thân bị phân đoạn. 32×32 — vẫn đọc rõ N + 3 node + đường chéo, cột phải thành thân chấm đoạn. 16×16 — còn nhận ra glyph họ NH (squircle + chéo N + node góc), các đoạn nhập thành thân chấm. Đạt yêu cầu nhận diện gia đình ở cả 2 size kiểm.
- **Gắn vào app:** module mới `src/icon.rs` — `logo_rgba()` giải mã PNG 256 nhúng (`image` 0.25, default-features=false, chỉ feature `png`) dùng chung cho: icon cửa sổ (`main.rs` → `ViewportBuilder::with_icon`, fail thì chạy không icon) và icon tray Windows (`tray.rs::make_icon` dùng logo thay vòng tròn vẽ tay; fallback vòng tròn cũ còn giữ khi giải mã fail). Icon EXE: `build.rs` + `winresource` 0.1.34 khai báo ở `[target.'cfg(windows)'.build-dependencies]`, khối gắn icon chỉ biên dịch khi build script chạy trên host Windows (CI windows-latest) → build Linux không đổi hành vi. README.md: logo ở đầu trang (width 128).
- **Kiểm chứng:** `cargo test` **52/52 PASS**; `cargo build --release` Linux OK; `cargo check --target x86_64-pc-windows-gnu` OK (chỉ warnings cũ). **NOT_VERIFIED:** việc nhúng .ico vào .exe thật chỉ chạy khi CI build trên windows-latest (chưa đẩy tag ở lượt này) — ở máy này mới kiểm tới mức check target GNU + winresource đã vào Cargo.lock.
- **Binary:** 5.536.688 → **5.574.512 bytes** (**+37.824 B, +0,68%**) — PNG 256 nhúng + bộ giải mã PNG của crate `image`.
- **Phát hành:** logo ra mắt ở bản **v0.1.1** — https://github.com/ngohuunam/nh-logs/releases/tag/v0.1.1 (asset `nh-logs-v0.1.1-windows-x64.exe` do CI windows-latest build từ tag `v0.1.1`).

## 13. Đợt sửa v0.1.2 (theo ảnh chạy thật của chủ dự án)

Chủ dự án chạy v0.1.1 trên Windows với daemon thật (v0.7.13) và phản hồi 4 điểm: (1) giao diện xấu — chữ dồn trái, hàng quá cao, thừa khoảng trống bên phải; (2) có cửa sổ cmd đi kèm app; (3) dữ liệu không tự nhảy — SSE báo "Mất kết nối", phải bấm "Tải lại"; (4) thua xa Web UI hiện tại (compact, nhiều thông tin). Đợt này sửa cả 4, đối chiếu trực tiếp 2 ảnh chụp của chủ dự án (app thật + Web UI cùng dữ liệu).

### 13.1 Phase A — Probe trên daemon thật (qua bridge Lenovo, đã dọn file probe sau khi dùng)

Hai lượt probe bằng pytest chạy trên máy Lenovo (import-time, ghi JSON rồi đọc lại; cả 6 file probe/kết quả đã xoá khỏi repo Lenovo sau khi đọc):

- `GET /health` → 200, daemon **v0.7.13**, routing_version 50.
- **`POST /api/sse/ticket` KHÔNG header → 403 `{"detail":"Same-origin CSRF failed"}`** — đây là gốc rễ điểm (3). Đọc nguồn backend thật (atom `L0_foundation/principal_auth::verify_same_origin_csrf`): method không-an-toàn (POST/DELETE) bắt buộc có ít nhất một khai báo same-origin — `Origin` (netloc == Host), `Referer`, hoặc `Sec-Fetch-Site: same-origin` — và client phải loopback (khi không đặt admin token). Trình duyệt tự gửi các header này nên Web UI qua; client trần như nh-logs (và urllib của probe) bị chặn. Ticket store: hạn 30s, dùng 1 lần.
- **Probe 2 xác minh chiều dương:** POST ticket kèm `Origin: http://127.0.0.1:8000` + `Sec-Fetch-Site: same-origin` → **200 `{"ticket": ...}`** (43 ký tự); `GET /api/events?ticket=` → **200 `text/event-stream`**, block đầu `event: connected` + `data: {"routing_version": 50, "catalog_revision": 400, "principal": "ui_admin"}` — đúng shape parser hiện có. Không ticket → 401 `Missing, expired, or used SSE ticket`.
- Cùng guard này áp cho cả POST/DELETE tags — bản cũ chắc chắn cũng 403 trên daemon thật; đã sửa chung (mục 13.2.3).
- **Shape item thật:** có thẳng `leg_id` ("XING-2"), `warning_count`, `drift_count`, và `limit_usage: [{level, target_id, target_label, allow: 104, max: 105, scope: "session", used: 63, exceeded}]` — Web UI lấy dòng scope="session" vẽ chip `sess 63/104 (105)` (đối chiếu: allow/max trong item thật khớp nguyên văn chip trên ảnh Web UI; used tăng dần theo từng request trong session).
- **Summary requests:** `{total_requests, error_rate_pct, p95_latency_ms, total_cost_vnd, cache_hit_pct}` — không có số đếm theo outcome; số đếm chip lấy từ **`GET /api/logs/facets`** (cùng bộ param lọc) → `{total, outcomes: [{value, count}...], counters: {has_failover, has_drift, has_warnings, has_turn_limit, has_rc11_recovery, protocol_bridged, disconnected}, ...}`. Facet outcomes dùng outcome_category thật (`success/recovered/final_error/gate_blocked_all`).
- **Param cờ triage (đọc từ atom `http_logs_filter_params::parse_request_log_filters` + probe kiểm sống):** `has_failover=1`, `has_drift=1`, `has_warnings=1`, `has_turn_limit=1`, `has_rc11_recovery=1`, `protocol_bridged=1`, `exclude_disconnected=1` (Ẩn 499) — cả 3 param mẫu probe đều 200 và tổng thay đổi đúng kỳ vọng (has_failover 4.323, has_warnings 4.648, exclude_disconnected 28.349/28.407). Preset thời gian: `since_ts` epoch chạy đúng; mặc định Web UI là `since = "1h"` (filter-bar spec, từ v0.5.11).
- Lưu ý nguồn đối chiếu: bản sao `nh-router-git` trên VM là Web UI CŨ (chưa có preset/chip/facets) — các ánh xạ trên lấy từ nguồn thật trên Lenovo qua bridge + probe sống, không lấy từ bản sao cũ. Riêng hàm humanize độ trễ không tìm thấy trong nguồn tiếp cận được (implementation đã chuyển sang repo `nh-ui` riêng, không nằm trong các profile bridge) — quy tắc được suy từ 13 cặp số thật app↔Web cùng request trên 2 ảnh chụp (mục 13.2.2).

### 13.2 Phase B — Các sửa

1. **Cửa sổ cmd (điểm 2):** thêm `#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]` vào `src/main.rs`. Kiểm chứng tận nơi: build release target `x86_64-pc-windows-gnu` (llvm-mingw) ra exe 4.106.240 B, `llvm-objdump -x` cho **`Subsystem 00000002 (Windows GUI)`** — hết cửa sổ console. `--self-test` trên Windows sẽ không có stdout (đã ghi chú trong main.rs; self-test là công cụ dev chạy Linux).
2. **Layout parity (điểm 1 + 4):**
   - Hàng bảng **48px → 38px**, mọi ô 1 dòng, căn giữa dọc; thời gian 1 dòng `07-12 20:37:01` (`format::format_time_line` mới). Lượt (turns) cũng chuyển sang thời gian 1 dòng.
   - Độ trễ humanize `format::format_duration_ms` mới, port theo cặp số thật: 29.974→`30s`, 34.464→`34,5s`, 10.967→`11s`, 44.675→`44,7s`, 129.575→`2,2m`, ~61s→`1m`; <1s giữ `850 ms`; có test khoá đủ 13 cặp + biên đơn vị. Áp cho bảng Requests, hàng Lượt, panel chi tiết và attempt.
   - Cột co giãn theo bề ngang: các cột cố định giữ gọn (thời gian 124, loại 94, client 106, model 130, giao thức 62, tokens 262, độ trễ 62, chi phí 58, tags 84), cột **Đường đi nhận toàn bộ phần còn lại** (tối thiểu 190) — hết khoảng trống chết bên phải ở cửa sổ rộng, hết dồn cục ở cửa sổ hẹp. Tokens/Độ trễ/Chi phí **căn phải** cả header lẫn ô như Web.
   - Ô Đường đi 1 dòng: `XING-2 · sess 63/104 (105)` + badge Nguồn lỗi + badge `⚠ Wire (n)` nối tiếp (models thêm `leg_id`, `limit_usage`, helper `session_limit_chip` — có test với shape item thật); chữ dài cắt theo đầu ô, hover xem path + message đầy đủ.
   - Dòng tóm tắt: Cache % hiển thị **1 chữ số thập phân** như Web (`61,0%`, `33,0%`) thay vì làm tròn nguyên.
3. **Tự cập nhật (điểm 3):** `ApiClient`/`SseClient` gửi `Origin: <origin của base_url>` + `Sec-Fetch-Site: same-origin` cho **mọi POST/DELETE** (ticket SSE, gắn/gỡ tag) — khai báo đúng sự thật first-party (netloc của Origin == Host daemon), đúng cơ chế backend thiết kế, không lách. Kèm **poll dự phòng**: khi LIVE bật mà SSE không ở trạng thái Connected, app tự tải lại trang 1 mỗi **10s** (hàm thuần `sse::should_fallback_poll` + `PollGate`, có test từng điều kiện; chỉ trang 1, không khi panel đang mở/đang có chữ tìm/tạm dừng — đúng luật làm mới LIVE hiện hành); SSE nối lại là poll tự tắt. Dữ liệu không còn đứng yên kể cả khi SSE hỏng hẳn.
4. **Preset + chip nhanh (điểm 4):** hàng preset segmented **1H · 24H · 7N · 30N · 60N · Tất cả** ngay trên thanh lọc (thay combo trong mục nâng cao), mặc định **1H** như Web UI (config mới + reset bộ lọc đều về 1h). Chip outcome có số đếm từ facets: `Tất cả (119)`, `Thành công (107)`, `Đã cứu (7)`, `Lỗi cuối (5)`, `Cổng chặn (0)`. Hàng chip triage: **Có Failover / Có Drift / Có Cảnh báo / Hết lượt / RC11 Cứu / Dịch giao thức / Ẩn 499** — toggle, param đúng mục 13.1, số đếm facet hiện khi > 0 (Web ẩn số 0). Facets được nạp kèm mỗi lần tải (bản `facets_variant`: giữ lọc nền, bỏ outcome + cờ triage khỏi query facets để số đếm mọi lựa chọn luôn có nghĩa). Ghi chú lệch còn lại: trên ảnh Web UI, tổng header (129) khác tổng chip Tất cả (75) — không xác định được nguyên nhân từ nguồn tiếp cận được (implementation ở repo nh-ui riêng); bản app giữ facets nhất quán với bộ lọc hiện tại nên hai số này khớp nhau ở phía app.
5. **Stub + self-test nâng cấp theo hợp đồng thật:** stub mô hình CSRF (403 khi thiếu same-origin), ticket dùng 1 lần (401 khi sai/thiếu), endpoint `POST /__control {"sse_fail": bool}` mô phỏng SSE hỏng, `/api/logs/facets` đúng shape, fixture thêm `leg_id`/`limit_usage`/`warning_count` + lọc triage/since_ts. Self-test **14/14 case PASS** (11 cũ + `v12-facets`, `v12-sse-csrf-negative` — POST trần bị 403 đúng detail, `v12-sse-fail-fallback` — events 500 thì cổng poll mở). `cargo test` **60/60 PASS** (52 cũ + 8 mới: duration/time-line, origin + triage params, shape item thật + chip sess, facets, cổng poll).
6. **GUI smoke (Xvfb 1600×900, dataset 40 dòng mô phỏng dữ liệu thật):** so với ảnh Web UI của chủ dự án — mật độ hàng tương đương (38px vs ~33px của Web, vẫn hơi cao hơn một chút), thời gian 1 dòng, chip `sess 63/104 (105)` khớp, độ trễ humanize khớp từng giá trị đối chiếu (`30s`, `34,5s`, `2,2m`, `1m`...), cột số căn phải và bảng lấp đầy bề ngang cửa sổ, chip preset/outcome/triage đủ hàng và đúng số đếm, chấm LIVE xanh (SSE nối được stub ngay). Ảnh: `/tmp/nh-logs-v12-smoke.png` (bản chụp phiên làm việc; dataset stub mô phỏng, không phải dữ liệu thật).

### 13.3 NOT_VERIFIED còn lại

- **SSE với daemon thật chỉ được chứng minh ở mức probe** (ticket 200 + stream `connected` chảy qua urllib trên chính máy Lenovo) — vòng SSE đầy đủ của app (reconnect dài hạn, `request_logged` trực tiếp) chỉ chốt được khi chủ dự án chạy bản build mới trên Windows.
- Bản build windows-gnu tại VM dùng cho kiểm PE subsystem; bản phát hành chính thức vẫn do CI windows-latest (MSVC) build khi đẩy tag — đợt này **chưa push/tag/release** theo lệnh (chỉ commit local, version giữ 0.1.1 trong Cargo.toml; "v0.1.2" là tên đợt sửa).
- Quy tắc humanize độ trễ suy từ cặp số ảnh chụp (không đọc được nguồn nh-ui) — các biên hiếm (đúng 60s, >1h) theo cùng quy tắc làm tròn 1 thập phân, chưa có mẫu Web đối chiếu.
- Số đếm chip trên Web UI có lệch nội bộ (129 vs 75) chưa rõ nguyên nhân — xem ghi chú mục 13.2.4.

### 13.4 Đợt v0.1.2b — Hàng mỏng còn 2/3 (lệnh chủ dự án 2026-12-07)

Chủ dự án xem ảnh smoke v0.1.2 và chốt: hàng **vẫn quá dày — mỏng bằng 2/3**, tức 38px → **25px**. Đã làm:

- `ROW_H` bảng Requests **38.0 → 25.0**. Không phải giảm cỡ chữ: chữ lớn nhất trong hàng là 12px (line ~17px), badge/chip ~19px — vẫn lọt trong 25px, dấu tiếng Việt không bị cắt (kiểm pixel ở crop 2×: "Đứt luồng SSE", "Đường", "0đ" nguyên vẹn; chip TEXT + TOOL / sess / ⚠ Wire / tag đều nằm gọn trong hàng).
- **Bẫy pitch:** đo pixel trên smoke cho thấy pitch thực tế ban đầu là ~50px chứ không phải 38 — egui cộng `item_spacing.y` mặc định (3px × 2) + `Separator` mặc định (spacing 6px) vào mỗi hàng. Chỉ đổi hằng số thì pitch mới 37px (chưa đạt 2/3 phần nhìn thấy). Đã xử lý trong phạm vi bảng: `item_spacing.y = 0` trong ScrollArea của bảng Requests và Lượt, separator của bảng dùng `Separator::spacing(0.0)` (đường kẻ còn 1px). **Pitch đo lại trên ảnh smoke cuối: đúng 25px/hàng** (38 dòng liên tiếp đều 25).
- Hàng **Lượt** đồng bộ: bỏ khối dọc 2 dòng turn/session → gộp 1 dòng `turn · session …` (hover xem đầy đủ), margin dọc frame 4px → 1px; pitch Lượt ~27px (nút "Mở rộng" là phần tử cao nhất), badge VISION/TEXT + TOOL và badge lỗi nằm gọn.
- Kiểm chứng: `cargo test` **60/60 PASS** (không test nào khoá chiều cao hàng cũ), self-test **14/14 PASS** exit 0, GUI smoke Xvfb 1600×900 cùng dataset 40 dòng như v0.1.2: ảnh `/tmp/nh-logs-v12b-smoke.png` — 40 dòng lọt gần trọn một màn hình (trước ~17 dòng), mật độ đã mỏng hơn cả Web UI (~33px). Ghi chú môi trường: VM mất gói `libxkbcommon-x11-0` sau thay máy (bài học cũ) — smoke chạy bằng cách trích .deb vào /tmp + `LD_LIBRARY_PATH`, không cài hệ thống.
- Commit local, **chưa push/tag/bump version** (Cargo.toml giữ 0.1.1) — chờ lệnh phát hành.

### 13.5 Phát hành v0.1.2 (2026-12-07)

- **Đã phát hành:** toàn bộ đợt sửa §13 (gồm §13.4 hàng 25px) ra mắt ở bản **v0.1.2** — https://github.com/ngohuunam/nh-logs/releases/tag/v0.1.2 (asset `nh-logs-v0.1.2-windows-x64.exe` do CI windows-latest build từ tag `v0.1.2`).

## 14. Đợt sửa v0.1.3 — tray + SSE recovery (theo chạy thật của chủ dự án)

Chủ dự án chạy v0.1.2 trên Windows thật và báo 4 lỗi: (1) mở được một lúc
là "Mất kết nối" và không bao giờ tự hồi; (2) thu nhỏ xuống system tray
là không mở lại được; (3) không thoát được chương trình; (4) nút "Mở Web
UI" bấm không có tác dụng — "system tray không làm gì được". Cả 4 đều nằm
đúng vùng NOT_VERIFIED trước đây (tray runtime + SSE dài hạn trên Windows
thật). Đợt này audit tận code path rồi sửa theo kiểu "đúng theo cấu
trúc", không vá triệu chứng.

### 14.1 Audit — root cause thật tìm thấy trong code

**A. SSE không bao giờ hồi — hai root cause, một giả thuyết bị bác:**
- *Bị bác:* nghi ngờ đường reconnect quên header same-origin. Đọc code:
  `SseClient::sse_ticket()` (api.rs) mang Origin + Sec-Fetch-Site và được
  gọi mới trong `connect_and_read` ở MỌI attempt (client mới mỗi lần) —
  không hề lệch. Nay trích thành helper dùng chung duy nhất
  `api::sse_ticket_headers()` + unit test khoá tính ổn định giữa các lần
  dựng (mọi attempt N đều ra cùng bộ header).
- *Root cause 1 (chính):* `ApiClient::new_sse` chỉ đặt
  `connect_timeout(5s)`; vòng đọc chặn trực tiếp trên
  `BufReader::read_line` của reqwest blocking — API này của reqwest
  0.12.28 KHÔNG có read_timeout (đã kiểm chứng trong source crate:
  `read_timeout` chỉ có ở ClientBuilder bản async). Stream im lặng/
  half-open (daemon hiccup, socket treo) → read_line chặn VÔ HẠN: thread
  SSE không EOF, không lỗi, không reconnect, không kiểm tra lại cờ stop.
  UI suy "Mất kết nối" sau 15s và không gì cứu được nữa — khớp triệu
  chứng "mở được 1 lúc là mất kết nối" rồi chết hẳn.
- *Root cause 2:* liveness tính theo EVENT ĐÃ PARSE — `last_event_at`
  chỉ cập nhật khi có `SseMsg::Event`. Dòng comment keepalive (`: ...`)
  bị `SseParser` nuốt im lặng → stream khỏe nhưng yên tĩnh (chỉ
  keepalive chảy) vẫn bị tuyên Lost sau 15s.
- *Vệ sinh kèm:* bộ đếm failure của vòng reconnect được reset SAU khi đã
  phát trạng thái + ngủ backoff, nên lần đứt sau một phiên sống vẫn bị
  nhiễm số đếm cũ.

**B. Tray chết hoàn toàn — deadlock theo thiết kế:**
- Sự kiện tray chỉ được đọc bằng `TrayHandle::poll_action()` (try_recv)
  NGAY TRONG `egui update()`. Khi cửa sổ ẩn xuống tray, update() ngừng
  chạy (không còn frame) → đoạn code duy nhất có thể hiện lại cửa sổ chỉ
  chạy khi cửa sổ đang được vẽ. Menu Thoát cũng nằm trong cùng poll đó
  → cả "không mở lại được" lẫn "không thoát được" cùng một gốc. Tray
  icon bản thân được tạo đúng thread (main thread, trong closure tạo
  app của eframe) và tạo thành công — chết ở khâu *phân phối sự kiện*,
  không phải khâu tạo icon.

**C. "Mở Web UI" im lặng:**
- `open_browser` bản Windows chạy `cmd /C start "" <url>` và NUỐT kết
  quả (`let _ =`). cmd là tiến trình console; spawn từ app
  GUI-subsystem (không console, từ đợt sửa v0.1.2) hỏng mà không để lại
  dấu vết nào trong UI — bấm nút như không.

### 14.2 Cách sửa

- **SSE:** mỗi lần nối có 1 thread đọc dòng riêng đẩy từng dòng qua mpsc;
  vòng chính chờ bằng `recv_timeout(250ms)` nên luôn tỉnh để kiểm tra
  stop và chạy watchdog im lặng `STREAM_SILENCE_LIMIT = 20s` — quá 20s
  không một dòng nào thì bỏ lần nối, reconnect bằng TICKET MỚI (backoff
  1/2/4/8s giữ nguyên, vòng lặp không bao giờ bỏ cuộc). Mọi byte nhận
  được (event, keepalive, dòng trống) đều nuôi liveness qua
  `SseMsg::Activity` (gộp ≤1/giây); `derive_state` nay đo từ mốc BYTE
  cuối, giữ nguyên cửa sổ 15s của SPEC §3.4. Reset bộ đếm failure được
  chuyển lên trước khi tính trạng thái khi lần nối đã chảy byte. Đánh
  đổi đã ghi trong code: socket chết im lặng tuyệt đối có thể rò tối đa
  1 thread đọc/sự cố (kẹt trong read_line tới khi socket lỗi hoặc tiến
  trình thoát).
- **Tray:** thêm thread pump sự kiện riêng (`TrayHandle::
  spawn_event_pump`, chỉ Windows): CHẶN trên `MenuEvent::receiver()`
  (recv_timeout 200ms để còn liếc `TrayIconEvent`), dịch sang
  `TrayAction`, gửi mpsc về app và gọi `Context::request_repaint()`
  qua ctx_handle dùng chung — đánh thức được egui kể cả khi cửa sổ đang
  ẩn. update() chỉ rút action ra xử lý (Show → Visible(true)+Focus;
  double-click icon = Show). Thoát đi qua `quit_app()` dùng chung: đặt
  cờ `quitting` (close_requested không còn bị chặn xuống tray), dừng
  SSE, `ViewportCommand::Close`, rồi `std::process::exit(0)` làm đường
  ra bảo đảm. Đóng cửa sổ chỉ thu xuống tray KHI tray tạo thành công;
  tray hỏng → đóng là thoát. Thêm nút **"Thoát"** trong cửa sổ Cấu hình
  — đường thoát độc lập hoàn toàn với tray.
- **Mở Web UI:** Windows chuyển sang `rundll32
  url.dll,FileProtocolHandler <url>` (mở URL chuẩn, không cần console);
  `open_browser` trả `Result` và cả 3 điểm gọi (nút topbar, menu tray,
  nút "Mở leg trong Web UI" ở panel chi tiết) đi qua `open_web_ui()`
  duy nhất — lỗi hiện đỏ ngay trên topbar (`browser_note`), hết fail
  im lặng.

### 14.3 Kiểm chứng

- `cargo test --release`: **62/62 PASS** (60 cũ + 2 mới:
  `api::sse_ticket_headers_stable_for_every_attempt`,
  `sse::liveness_from_byte_activity_keepalive_only`; test backoff cũ
  giữ nguyên).
- Self-test với stub: **15/15 PASS** (14 cũ + case mới
  `v13-sse-reconnect`: stub phát connected + request_logged rồi đóng
  stream → `run_sse_loop` thật của app tự xin ticket MỚI — stub bắt
  CSRF + ticket dùng 1 lần nên thiếu header là không qua — và nhận
  `connected` lần 2, connected_count=2).
- `cargo check --target x86_64-pc-windows-gnu`: **PASS** — đường tray
  pump (tray-icon MenuEvent/TrayIconEvent receivers) compile cho
  Windows.
- Build release Linux OK; smoke Xvfb 1600×900 với stub: app mở, bảng +
  chip + toast render đúng, chấm trạng thái hiện "Đang nối lại…" đúng
  nhịp stub đóng/mở stream liên tục (ảnh /tmp/nh-logs-v13-smoke.png).

### 14.4 NOT_VERIFIED (chỉ chủ dự án chốt được ở lần chạy tới)

- **Tray runtime trên Windows thật:** menu tray mở lại cửa sổ sau khi
  ẩn, double-click, Thoát từ tray — mới chứng minh ở mức compile
  (windows-gnu check) + kiến trúc pump; hành vi thật trên desktop
  Windows chỉ khẳng định được khi chủ dự án chạy bản mới.
- **SSE dài hạn với daemon thật:** vòng reconnect + watchdog đã chứng
  minh với stub mô hình đúng daemon (CSRF, ticket 1 lần, đóng stream);
  độ ổn định nhiều giờ với daemon thật (keepalive cadence thật của
  daemon, các kiểu rớt mạng thật) vẫn cần lần chạy thật tiếp theo.
- Commit local, **chưa push/tag/bump version** (Cargo.toml giữ 0.1.2) —
  chờ lệnh phát hành v0.1.3.

### 14.5 Phát hành v0.1.3 (2026-12-08)

- **Đã phát hành:** toàn bộ đợt sửa §14 ra mắt ở bản **v0.1.3** — https://github.com/ngohuunam/nh-logs/releases/tag/v0.1.3 (asset `nh-logs-v0.1.3-windows-x64.exe` do CI windows-latest build từ tag `v0.1.3`).

## 15. Kiểm chứng với daemon thật qua tailnet (2026-12-08)
Đường vào: Tailscale Serve sẵn có trên Lenovo — https://nhn-lenovo.tail2f8d1e.ts.net:8000 → proxy 127.0.0.1:8000 (daemon giữ bind loopback; tray_config.json đã hoàn nguyên byte-identical, sha 54b53e52). Kết quả kiểm trực tiếp với daemon v0.7.13:
- health 200; requests 28.623 dòng thật; facets đủ outcome counts (success 27.767 / recovered 582 / final_error 251).
- detail + diagnostics 200 khi dùng request_id (app dùng đúng request_id; ID số bị 404 là lỗi của phép test, không phải app).
- turns 6.678, expand 200; export CSV outcome 208 KB, JSONL turns 6 MB.
- Tags: gắn → hiện → xoá → mất trọn vòng trên daemon thật (tag tạm nh-logs-selftest) — T-AUTH-3 CHỐT.
- SSE: ticket cấp ngay với header của app; stream 200 text/event-stream, event connected (principal ui_admin); 12 keep-alive `: keep-alive` trong 125s ngâm (nhịp ~10s nếu đều — đường test qua 2 lớp proxy có đệm nên không đo chính xác cadence; kết luận chắc chắn: daemon CÓ gửi keep-alive, liveness theo byte của v0.1.3 được nuôi). Không có request_logged trong cửa sổ ngâm vì router không có traffic từ 07:25 cùng ngày (sự thật dữ liệu, không phải lỗi — export since 1h = 0 dòng là đúng).
- Còn NOT_VERIFIED duy nhất: tray runtime trên desktop Windows (mở lại/thoát từ khay) — không có đường tự test từ VM.

## 16. v0.1.4 — tray vẫn chết trên Windows thật + làm lại 2 đường + log chẩn đoán (2026-12-09)
- Chủ báo 2026-12-09 08:38: v0.1.3 chạy thật vẫn không mở lại cửa sổ từ tray, không thoát được từ tray. Kiến trúc pump-thread của v0.1.3 KHÔNG cứu được — nguyên nhân chính xác chưa xác định được từ xa (không có desktop Windows để tái hiện); ngừng đoán mò, chuyển sang (a) hai đường nhận sự kiện độc lập và (b) log chẩn đoán ghi file để lần chạy tới có bằng chứng.
- Thay đổi:
  1. **Đường 2 — poll trực tiếp trong update()**: app tự rút MenuEvent/TrayIconEvent receiver mỗi frame (tray::poll_direct). Receiver là kênh crossbeam dùng chung: pump thread và update() là 2 consumer cạnh tranh, mỗi sự kiện chỉ tới đúng 1 nơi, không xử lý trùng.
  2. **Khi cửa sổ ẩn, update() tự hẹn repaint mỗi 400ms** (request_repaint_after theo cờ window_hidden) — update() không còn phụ thuộc hoàn toàn vào request_repaint từ pump mới chạy được lúc ẩn.
  3. **Show thêm Minimized(false)** giữa Visible(true) và Focus.
  4. **Log chẩn đoán** src/log.rs → %APPDATA%\nh-logs\nh-logs.log: ghi start + version, tray create OK/FAIL, pump start, từng menu event thô (id) ở cả 2 đường, từng tray action được xử lý, hide/show/quit. Mở Cấu hình thấy dòng phiên bản + đường dẫn log để đối chiếu bản đang chạy.
  5. Gọn tray.rs: ID menu thành hằng dùng chung (action_for_id), bỏ lưu id trùng trong TrayHandle.
- Kiểm chứng tại VM: cargo test --release 62/62 PASS; self-test stub OK (gồm SSE reconnect); cargo check --target x86_64-pc-windows-gnu PASS. Runtime tray Windows vẫn NOT_VERIFIED cho tới khi chủ chạy v0.1.4 — lần này nếu còn lỗi, file nh-logs.log sẽ cho biết sự kiện có tới app hay không (phân biệt lỗi phân phối sự kiện của tray-icon/winit với lỗi xử lý của app).

### 16.1 Phát hành v0.1.4 (2026-12-09)
- **Đã phát hành:** đợt sửa §16 ra mắt ở bản **v0.1.4** — https://github.com/ngohuunam/nh-logs/releases/tag/v0.1.4 (CI windows-latest xanh lượt đầu từ tag v0.1.4, commit 7ac8871c). Chờ chủ chạy thật: nếu tray vẫn lỗi, file %APPDATA%\nh-logs\nh-logs.log là bằng chứng để sửa tiếp đúng khâu.

## 17. v0.1.5 — gốc rễ tray chết ĐÃ XÁC ĐỊNH bằng log v0.1.4 (2026-12-09)
- Log chủ gửi (chạy v0.1.4, start_in_tray): `tray create OK`, `tray pump start`, `window hidden (start_in_tray)`, rồi **pump nhận đủ `menu event id=show` (1796782103.789) và `id=quit` (1796782111.524)** — nhưng KHÔNG có dòng `tray action`/`window shown`/`quit_app` nào: **egui update() không bao giờ chạy lại sau khi cửa sổ ẩn**, dù pump gọi request_repaint và update() có hẹn request_repaint_after 400ms. Kết luận: eframe 0.29 không lên frame cho viewport đang invisible → mọi kiến trúc "gửi action qua kênh chờ update() xử lý" đều chết khi ẩn. Khâu hỏng KHÔNG nằm ở tray-icon (sự kiện tới app đầy đủ) mà ở vòng frame của eframe khi ẩn.
- Sửa v0.1.5 — **thread pump TỰ THỰC THI** các action không cần state app, tại chỗ, không qua update():
  - Quit → log + `process::exit(0)` ngay trong pump.
  - Show/OnlyErrors/double-click → gửi thẳng ViewportCommand Visible(true)/Minimized(false)/Focus qua egui Context từ thread pump (Context Send+Sync) + vẫn chuyển kênh để update() áp state (cờ hidden, lọc lỗi) khi cửa sổ hiện lại.
  - OpenWebUi → pump tự mở trình duyệt (open_url chuyển về tray.rs dùng chung với app), không chuyển kênh để tránh mở 2 lần.
  - TogglePause → vẫn qua kênh (cần state app; áp dụng khi cửa sổ hiện lại).
  - Đường poll_direct trong update() giữ nguyên làm dự phòng cho lúc cửa sổ đang hiện.
- Kiểm chứng tại VM: cargo test --release 62/62 PASS; self-test stub OK; cargo check windows-gnu PASS. Runtime Windows vẫn cần chủ chạy thật — log v0.1.5 sẽ có thêm dòng `pump quit -> process::exit(0)` / `pump menu: viewport show cmds sent` xác nhận đường mới.

### 17.1 Phát hành v0.1.5 (2026-12-09)
- **Đã phát hành:** đợt sửa §17 ra mắt ở bản **v0.1.5** — https://github.com/ngohuunam/nh-logs/releases/tag/v0.1.5 (asset 3.977.216 byte, CI windows-latest xanh từ tag v0.1.5, commit ed85c5c0). Chờ chủ chạy thật xác nhận tray; log v0.1.5 phải có dòng `pump menu: viewport show cmds sent` / `pump quit -> process::exit(0)`.

## 18. v0.1.6 — Show phải đi qua Win32, và sửa chớp cửa sổ lúc khởi động (2026-12-09)
- Log v0.1.5 chủ gửi: Quit chạy đúng (`pump quit -> process::exit(0)`), nhưng Show vẫn không hiện cửa sổ dù pump đã gửi ViewportCommand (`viewport show cmds sent` có, cửa sổ không lên, update() không chạy). Kết luận: **lệnh viewport của egui chỉ được áp khi có frame — mà viewport invisible thì không frame nào chạy, kể cả để áp lệnh Visible(true)**. Đường egui tự cứu chính nó là ngõ cụt.
- Sửa v0.1.6:
  1. **Hiện cửa sổ bằng Win32 trực tiếp** (FFI user32, không thêm crate): pump tìm HWND theo tiêu đề "NH Logs" + khớp PID tiến trình, gọi ShowWindow(SW_SHOW/SW_RESTORE) + BringWindowToTop + SetForegroundWindow ở mức OS — không qua egui/winit. Cửa sổ hiện → winit có sự kiện → frame chạy lại → update() rút action trong kênh đồng bộ state. Lệnh egui giữ làm đường phụ. Log mới: `win32 show: ShowWindow OK hwnd=...` (hoặc dòng lỗi FindWindow/pid để chẩn đoán tiếp).
  2. **Hết chớp cửa sổ khi start_in_tray**: main.rs tạo viewport với `with_visible(!cfg.start_in_tray)` — ẩn ngay từ lúc tạo, không còn hiện 1 frame rồi mới ẩn. Nếu tray dựng hỏng, frame đầu tự hiện lại cửa sổ (không kẹt ngoài tray không lối vào).
- Kiểm chứng tại VM: cargo test --release 62/62 PASS; self-test stub OK; cargo check windows-gnu 0 lỗi. Runtime Windows: chờ chủ chạy v0.1.6.

### 18.1 Phát hành v0.1.6 (2026-12-09)
- **Đã phát hành:** đợt sửa §18 ra mắt ở bản **v0.1.6** — https://github.com/ngohuunam/nh-logs/releases/tag/v0.1.6 (CI windows-latest xanh từ tag v0.1.6, commit c9f2d42c). Chờ chủ chạy thật xác nhận: mở lại từ tray (log phải có `win32 show: ShowWindow OK`) + khởi động không còn chớp cửa sổ.

## 19. v0.1.7 — bảng phải thẳng hàng: badge cố định 17px, cắt chữ đo thật, clip theo ô; "Chỉ lỗi" thành nút bật/tắt; gỡ chớp lần mở đầu (2026-12-09)
- Chủ phàn nàn kèm ảnh chụp bản thật: cột không thẳng hàng, chữ tràn cột, badge có màu cao hơn hàng đè cả lên/dưới; thêm 2 lỗi: mở lần đầu vẫn chớp cửa sổ; nút "Chỉ lỗi" bật xong không tắt được.
- Gốc rễ bảng (đọc code + đối chiếu ảnh): badge_ui/chain_badge dùng Frame + Label — nhãn dài (vd "Client ngắt (499)") bị wrap 2 dòng trong ô hẹp → badge phình ~34px > hàng 25px, Align::Center sơn tràn cả 2 phía; chữ đường đi cắt bằng ước lượng 6.4px/ký tự + chừa chỗ badge cố định 150/92px nên tràn/thừa vô tổ chức; ô Tokens không truncate/clip nên tràn trái sang cột Đường đi.
- Sửa:
  1. badge_paint mới: đo bề rộng chữ bằng font thật, allocate đúng (chữ + 12px) × **17px cố định**, painter vẽ nền + chữ — không wrap, không vượt hàng. badge_width() cho cột Đường đi chừa chỗ theo số đo từng badge; elide_to_width() cắt chữ theo pixel đo thật (tìm nhị phân + "…"); clip cứng theo rect của ô Đường đi/Tokens/Tags.
  2. "Chỉ lỗi": selectable_label 2 chiều — bấm lại là tắt, có trạng thái đang bật. (Chip "Tất cả" ở hàng chip vẫn là đường về cũ; từ nay nút topbar tự tắt được.)
  3. Chớp lần mở đầu: pump chỉ còn Win32 là đường hiện cửa sổ duy nhất (SW_RESTORE chỉ khi cửa sổ đang iconic thật; bỏ gửi Visible/Minimized của egui từ pump khi Win32 đã hiện được; handle Show trong update() bỏ Visible/Minimized trùng, chỉ Focus) — một lần mở chỉ một hệ ra lệnh hiển thị.
- Kiểm chứng: cargo test --release 62/62 PASS; self-test stub OK; windows-gnu check 0 lỗi; **GUI smoke Xvfb + ảnh chụp kiểm tận mắt**: badge lọt gọn trong hàng, cột thẳng, số căn phải đều (shots/v017-smoke-4.png + bản zoom v017-smoke-5-zoom.png). Lưu ý môi trường: VM mất libxkbcommon-x11 sau thay máy — trích .deb libxkbcommon-x11-0 + libxcb-xkb1 vào /tmp/xkblib + symlink .so + LD_LIBRARY_PATH mới chạy được GUI smoke.

### 19.1 Phát hành v0.1.7 (2026-12-09)
- **Đã phát hành:** đợt sửa §19 ra mắt ở bản **v0.1.7** — CI windows-latest xanh (run 48227244611, commit 06cbe472). Chủ xem ảnh zoom smoke và **chưa duyệt**: "này vẫn ko thẳng cột / chưa đc" — trong ảnh zoom, header và hàng dữ liệu vẫn lệch nhau, badge lỗi trong cột Đường đi nhảy vị trí theo độ dài chữ đường đi. Đợt sửa §20 thay toàn bộ cách dựng bảng.

## 20. v0.1.8 — bảng VẼ TAY bằng painter trên lưới tọa độ cố định (2026-12-09)
- Nhận định lại: chừng nào hàng còn dựng bằng layout ngang của egui (mỗi ô là một widget, bề rộng do layout tính), header và hàng vẫn có thể lệch nhau và badge vẫn nhảy theo nội dung. Cách duy nhất thẳng theo cấu trúc: **bỏ layout khỏi bảng**.
- Sửa: render_table viết lại — tính một lần mảng độ lệch cột `xs[]` từ các bề rộng cố định + cột Đường đi flex; header và mọi hàng **sơn bằng painter tại đúng tọa độ xs**, từng ô clip cứng theo rect của nó; hàng là rect 25px + interact click (không widget con). Cột Đường đi chia 2 vùng cố định: [chữ cắt theo pixel đo thật][badge lỗi/drift bắt đầu tại x cố định] — badge lỗi thành một cột con thẳng hàng ở mọi hàng. Badge trong bảng vẽ bằng badge_paint_at (nền + chữ tại tọa độ cho trước, cao 17px). Tooltip theo ô tính từ vị trí chuột trên lưới.
- Kiểm chứng định lượng trên ảnh smoke Xvfb (shots/v018-smoke-1.png, đo pixel bằng PIL, ngưỡng ink >45): tọa độ bắt đầu của từng cột **giống hệt nhau ở header và cả 5 hàng** — Thời gian x=14, badge Loại x=138, badge Client x=232, Model x=338, badge Giao thức x=468, chữ Đường đi x=530, **badge lỗi x=766 ở mọi hàng có badge**, mép phải Tokens x=1220, Độ trễ x=1282, Chi phí x=1341, Tags x=1354. (Đo ở ngưỡng >75 từng cho lệch giả +6px ở badge nền xanh navy đậm — hạ ngưỡng mới thấy mép thật; hình học không đổi.)
- cargo test --release 62/62 PASS; self-test stub OK (gồm SSE reconnect); cargo check windows-gnu PASS. Chưa kiểm trên Windows thật — chờ chủ chạy v0.1.8: bảng với dữ liệu thật, bật/tắt "Chỉ lỗi", chớp lần mở đầu, tray.

### 20.1 Phát hành v0.1.8 (2026-12-09)
- **Đã phát hành:** đợt sửa §20 ra mắt ở bản **v0.1.8** — https://github.com/ngohuunam/nh-logs/releases/tag/v0.1.8 (asset nh-logs-v0.1.8-windows-x64.exe, 3.984.384 byte, CI windows-latest xanh từ tag v0.1.8, commit eb6c2477). Chờ chủ chạy thật xác nhận: bảng với dữ liệu thật (cột/badge thẳng), bật/tắt "Chỉ lỗi", mở lần đầu còn chớp không, mở lại/thoát từ tray.

## 21. v0.1.9 — chớp khởi động (gốc rễ trong source eframe), cột Giao thức chật, nhớ cấu hình, font đồng nhất (2026-12-09)
- Chủ chạy v0.1.8 với dữ liệu thật và báo 4 điểm: (1) mở lên vẫn vẽ cửa sổ chính trước rồi mới thu về tray — chớp; (2) cột Giao thức quá chật, badge "RESP→OAI" bị che mất nội dung, trong khi cột Đường đi thừa nhiều chỗ trống bên phải; (3) mở lên mặc định 1H, không nhớ cấu hình — mỗi lần mở phải cấu hình lại; (4) font các cột không đồng nhất, chữ to chữ bé.
- **(1) Gốc rễ chớp — đã đọc tận source eframe 0.29.1:** `EpiIntegration::post_rendering` (src/native/epi_integration.rs:312) gọi `window.set_visible(true)` **vô điều kiện** sau frame đầu tiên; builder còn bị ghi đè `.with_visible(false)` cứng ở glow_integration.rs:159. Tức `with_visible(false)` của app bị eframe phớt lờ theo thiết kế "chống white flash" của nó: cửa sổ luôn hiện đúng 1 frame đã vẽ, rồi lệnh Visible(false) của app mới được áp → chớp. Không sửa được từ API egui (ViewportBuilder 0.29 cũng không có with_minimized). Sửa v0.1.9: **startup hide watcher** (tray.rs, chỉ Windows, chỉ khi start_in_tray): thread riêng spawn từ main trước run_native, canh HWND "NH Logs" đúng PID mỗi 5ms trong 6s đầu, thấy visible là ShowWindow(SW_HIDE) ngay + ghi log `startup watcher: hid window after Nms` — chu kỳ 5ms thường kịp trước nhịp composite của DWM. Log v0.1.9 trên máy chủ sẽ cho số ms thực tế; vẫn cần chủ xác nhận bằng mắt trên Windows thật.
- **(2) Cột:** Giao thức 62 → **86** (badge dài nhất "RESP→OAI" ≈ 67px ở cỡ 12 + padding 12 + PAD 12 = vừa trong 86); Loại 94→104, Client 106→118, Model 130→172, Tokens 262→292, Độ trễ 62→66, Chi phí 58→66 — phần nới lấy từ cột Đường đi flex. BADGE_ZONE 208→232 theo cỡ badge mới.
- **(3) Nhớ cấu hình:** config.json thêm outcome, leg_id, cache_status, request_type, client_id, error_class, tag_filter, triage[7], live_on, win_x/win_y/win_w/win_h. App khôi phục toàn bộ khi mở (new()) và **tự đồng bộ xuống config** bằng sync_persisted_state: so snapshot mỗi frame, ghi gộp tối đa 1 lần/2s + ghi khi on_exit. Hình học cửa sổ khôi phục ở main.rs qua with_position/with_inner_size khi có số đã nhớ (≥800×500). Kiểm chứng thật: chuẩn bị config outcome=final_error + since_preset="" → mở GUI smoke thấy ngay chip "Tất cả" + "Lỗi cuối (1)" được chọn, nút "Chỉ lỗi" bật, bảng chỉ có đúng 1 dòng final_error, và win_x/win_w được app tự ghi vào config sau khi mở. (Trước đây chỉ since_preset/view_mode/page_size được nhớ; bộ lọc nâng cao + LIVE + hình học thì không — đúng ý chủ phàn nàn.)
- **(4) Font:** toàn bảng Requests về **một cỡ 12** (header, thời gian mono, model mono, đường đi, tokens/độ trễ/chi phí), badge 12px cao 19px (vẫn lọt hàng 25px); bảng Lượt cũng chuẩn hoá 11/11.5 → 12.
- Kiểm chứng tại VM: cargo test --release 62/62 PASS; self-test stub OK; windows-gnu check PASS; GUI smoke Xvfb (shots/v019-smoke-2.png + zoom v019-smoke-3-zoom.png): badge ANT→OAI hiện đầy đủ không clip, cột thẳng, font đều. Môi trường: /tmp/xkblib bị dọn sau ~8h (tmp reaper) — đã dựng lại bản bền ở ~/workspace/tools/xkblib cho các lần smoke sau.

### 21.1 Phát hành v0.1.9 (2026-12-09)
- **Đã phát hành:** đợt sửa §21 ra mắt ở bản **v0.1.9** — https://github.com/ngohuunam/nh-logs/releases/tag/v0.1.9 (asset nh-logs-v0.1.9-windows-x64.exe, 3.997.696 byte, CI windows-latest xanh từ tag v0.1.9, commit 9f90860a). Chờ chủ chạy thật xác nhận: khởi động ẩn còn chớp không (log phải có dòng `startup watcher: hid window after Nms` — số ms càng nhỏ càng vô hình), badge RESP→OAI hiện đủ, mở lại app thấy bộ lọc + vị trí/kích thước cửa sổ như lần trước, mở lại/thoát từ tray.

### 21.2 Phân tích log chủ gửi 2026-12-09 19:37 (v0.1.6 + v0.1.8)
- Phiên v0.1.6: start/tray/pump OK, Show từ tray OK (`win32 show: ShowWindow OK` + `window shown`), Quit từ tray OK — nhưng **không có bất kỳ dòng `window hidden (close -> tray)` nào** dù chủ bấm X trên cửa sổ chính ("bấm close trên cửa sổ chính ko tắt"). Tức trong phiên đó app không hề nhận/xử lý một close_requested nào. Mã xử lý close giống hệt từ v0.1.4 → v0.1.9 (đã diff qua git history) nên đây không phải lệch code giữa các bản; chưa xác định được vì sao riêng phiên v0.1.6 không có sự kiện đóng — cần log của v0.1.9 để đối chiếu tiếp.
- Phiên v0.1.8: Show OK; `window hidden (close -> tray)` xuất hiện **4 lần** trong ~4.5s (598.362 → 600.274 → 602.521 → 602.843) mà không có Show xen giữa — hoặc chủ test đóng lặp lại qua đường mở không ghi log, hoặc close_requested bị chốt lặp khi cửa sổ đã ẩn. Đóng→tray ở v0.1.8 hoạt động; Quit OK.
- Log chủ gửi **chưa có phiên v0.1.9** (không có dòng `startup watcher`) — chờ chủ chạy v0.1.9 và gửi đoạn log mới nếu close còn lỗi. Câu hỏi mở cho chủ: X = thu xuống tray (thiết kế hiện tại) hay X = thoát hẳn app.

## 22. v0.1.10 — nút X chết: chặn WM_CLOSE ở mức Win32 bằng window subclass (2026-12-09)
- Chủ xác nhận lại sau §21.2: "bấm X cửa sổ còn y nguyên, không tắt, không thu tray". Kết hợp log v0.1.6 (0 dòng close): sự kiện đóng đi qua egui `close_requested` **không tới được app** trong phiên thật của chủ — cùng họ lỗi với vụ Show (lệnh/sự kiện qua plumbing của egui không áp được khi cần), dù mã handler giống hệt mọi bản và đúng pattern chuẩn của egui 0.29 (đã đọc source egui-winit/eframe để xác nhận cơ chế: CloseRequested → ViewportEvent::Close → frame kế tiếp app đọc close_requested + CancelClose).
- Sửa theo đúng bài học v0.1.6 (việc sống còn của cửa sổ làm thẳng ở mức OS): **SetWindowSubclass** (comctl32) gắn proc vào HWND cửa sổ chính ngay khi tray pump khởi động (chỉ khi tray dựng thành công). Proc gặp **WM_CLOSE** (nút X, Alt+F4, menu hệ thống, nút đóng trên taskbar preview — tất cả dồn về WM_CLOSE) thì ShowWindow(SW_HIDE) tại chỗ, gửi TrayAction::HideToTray qua kênh tray để app đồng bộ window_hidden, và **nuốt message** (không DefSubclassProc) nên winit/egui không còn đường nào khác để hỏng. Mọi message khác qua DefSubclassProc như thường. Thoát thật không qua WM_CLOSE (Quit ở pump = process::exit; nút Thoát trong app = ViewportCommand::Close + exit) nên không bị chặn nhầm. Log mới: `close subclass install: hwnd=... ok=...` lúc khởi động và `win32 subclass: WM_CLOSE -> hidden to tray` mỗi lần bấm X. Handler egui close_requested giữ làm dự phòng.
- Kiểm chứng tại VM: cargo test --release 62/62 PASS; self-test stub OK; **cargo check --target x86_64-pc-windows-gnu PASS** (toàn bộ code subclass là Windows-only nên VM Linux không chạy thử được — chờ chủ xác nhận trên Windows thật qua 2 dòng log trên).

### 22.1 Phát hành v0.1.10 (2026-12-09)
- **Đã phát hành:** đợt sửa §22 ra mắt ở bản **v0.1.10** — https://github.com/ngohuunam/nh-logs/releases/tag/v0.1.10 (asset nh-logs-v0.1.10-windows-x64.exe, CI windows-latest xanh từ tag v0.1.10, commit 672f52b0). Chờ chủ chạy thật xác nhận: mở app có dòng `close subclass install: ... ok=1`; bấm X → cửa sổ thu về tray + dòng `win32 subclass: WM_CLOSE -> hidden to tray`; mở lại từ tray và Quit vẫn bình thường. Cộng các điểm còn treo của v0.1.9: chớp khi khởi động ẩn (dòng `startup watcher: hid window after Nms`), nhớ bộ lọc + hình học cửa sổ, badge RESP→OAI, font đều.

## 23. v0.1.11 — ba điểm chủ bắt tại trận 2026-12-09 21:00 (2026-12-09)
Ảnh chủ gửi (đang chạy bản có bảng vẽ tay, chưa rõ version — chính anh cũng không phân biệt được bản nào, và anh yêu cầu thêm version vào tiêu đề cửa sổ):
1. **Cột Đường đi cắt chữ vô lý:** mọi hàng đều hiện "XING-2 …" dù bên phải trống. Gốc rễ trong code: `text_zone = (widths[5] − PAD×2 − BADGE_ZONE).max(50)` — vùng badge cố định 232px bị trừ VÔ ĐIỀU KIỆN, kể cả hàng không có badge nào; cửa sổ của chủ có cột flex ≈ 290px nên vùng chữ bị ép còn 50px. Sửa: chỉ trừ vùng badge khi hàng thật sự có badge (error/drift); hàng không badge cho chữ dùng toàn bộ ô. Đã kiểm chứng bằng GUI smoke: hàng success hiện đủ "A-1 · sess 63/104 (105)", hàng có badge giữ badge ở cột con cố định.
2. **Mở lên vẫn chớp:** watcher 5ms của v0.1.9 chạy đua với nhịp quét màn hình — về lý thuyết vẫn thua khi DWM bận. Sửa dứt điểm theo hướng khác: khi start_in_tray, cửa sổ SINH RA Ở NGOÀI MÀN HÌNH (-32000,-32000) cỡ 1×1 (main.rs). eframe có ép hiện sau frame đầu thì hiện ở nơi không ai thấy. Lần mở thật đầu tiên từ tray, app nhận action Show thì tự đưa cửa sổ về hình học đã nhớ (field `offscreen_start` + `restore_geometry_cmds`); sync hình học bỏ qua trạng thái sinh này để không ghi đè hình học đã nhớ. Watcher giữ làm lớp dự phòng. Tray hỏng ở frame đầu: app tự kéo cửa sổ về hình học thật rồi hiện (không kẹt ngoài màn hình).
3. **Nút X vẫn chết:** bản chủ chạy lúc chụp có thể là v0.1.9 (chưa có subclass) — không phân biệt được vì tiêu đề không có version, chính là lý do có mục 4 dưới đây. Về cơ chế: subclass v0.1.10 chỉ chờ WM_CLOSE, nhưng cú bấm X đi qua WM_SYSCOMMAND/SC_CLOSE trước và chỉ thành WM_CLOSE nếu window proc gốc gọi DefWindowProc — nếu winit xử SC_CLOSE theo đường riêng thì WM_CLOSE không bao giờ sinh. Sửa v0.1.11: subclass chặn CẢ HAI điểm (WM_CLOSE và WM_SYSCOMMAND với (wparam & 0xFFF0) == SC_CLOSE), chốt IsWindowVisible chống xử trùng. Log đổi thành `win32 subclass: close -> hidden to tray`.
4. **Version trên tiêu đề cửa sổ (lệnh của chủ):** tiêu đề thành `NH Logs v<x.y.z>` qua hàm dùng chung `tray::window_title()`; cả 3 chỗ tìm cửa sổ theo tiêu đề (watcher, find_main_hwnd, subclass installer) chuyển sang hàm này.
- Kiểm chứng tại VM: cargo test --release 62/62 PASS; self-test stub OK; windows-gnu check 0 lỗi; GUI smoke xác nhận mục 1. Mục 2–3 là code Windows-only — bằng chứng cuối vẫn là log trên máy chủ (`close subclass install: ok=1`, `win32 subclass: close -> hidden to tray`).

### 23.1 Phát hành v0.1.11 (2026-12-09)
- **Đã phát hành:** đợt sửa §23 ra mắt ở bản **v0.1.11** — https://github.com/ngohuunam/nh-logs/releases/tag/v0.1.11 (CI windows-latest xanh từ tag v0.1.11, commit e45c1f49). Chờ chủ chạy thật xác nhận dứt điểm 3 điểm: (1) khởi động ẩn KHÔNG còn chớp (cửa sổ sinh ngoài màn hình); mở từ tray lần đầu cửa sổ về đúng vị trí/kích thước đã nhớ (`window restored from off-screen start`); (2) bấm X thu về tray, log có `close subclass install: ok=1` + `win32 subclass: close -> hidden to tray`; (3) cột Đường đi hiện đủ chữ ở hàng không badge. Tiêu đề cửa sổ từ bản này ghi rõ `NH Logs v0.1.11`.

## 24. v0.1.12 — bỏ nhãn "Đang tải lại…" khỏi luồng layout (2026-12-09)
- Chủ phàn nàn 2026-12-09 22:05: mỗi khi có record mới (SSE request_logged → app tự tải lại), chữ "Đang tải lại…" hiện ngay phía trên bảng trong luồng layout → bảng bị đẩy xuống một dòng, tải xong chữ mất → bảng bật lên lại; traffic sống liên tục nên UI chớp nhảy liên hồi, rất tức mắt.
- Gốc rễ: nhãn nằm trong CentralPanel ngay trước render_table/render_turns (`if self.loading { ui.label("Đang tải lại…") }` ở cả 2 mode) — chèn/xoá một widget trong luồng dọc là đổi chiều cao vùng chứa. Nhãn "Đang xuất file…" cùng block cũng cùng bệnh (nhẹ hơn vì ít khi xảy ra).
- Sửa: xoá cả 3 nhãn khỏi luồng; chỉ báo chuyển xuống thanh phân trang dưới cùng — một hàng ngang cố định, thêm chữ "Đang tải lại…"/"Đang xuất file…" ở cuối hàng không đổi chiều cao thanh nên vùng bảng đứng yên tuyệt đối. Lần tải đầu tiên (chưa có dữ liệu) vẫn hiện "Đang tải…" toàn panel như cũ — lúc đó chưa có bảng để mà nhảy.
- Kiểm chứng tại VM: cargo test --release 62/62 PASS; self-test stub OK; windows-gnu check 0 lỗi.

### 24.1 Phát hành v0.1.12 (2026-12-09)
- **Đã phát hành:** đợt sửa §24 ra mắt ở bản **v0.1.12** — https://github.com/ngohuunam/nh-logs/releases/tag/v0.1.12 (CI windows-latest xanh từ tag v0.1.12, commit 1dcc0fc4). Chờ chủ xác nhận trên traffic thật: record mới về liên tục mà bảng đứng yên, chỉ báo "Đang tải lại…" chỉ còn nhấp nháy ở thanh dưới cùng. Cộng các điểm treo của v0.1.11 (chớp khởi động, nút X, cột Đường đi) nếu anh chưa kiểm.

## 25. v0.1.13 — chế độ thu nhỏ (mini) (2026-12-09)
- Lệnh của chủ 2026-12-09 22:26: thêm tính năng thu nhỏ — cửa sổ thu lại chỉ còn 3 dòng log đầu tiên + nền transparency 65%.
- Cách vào/ra: nút "Thu nhỏ" ở topbar; nút "⤢ Mở rộng" nổi ở góc phải trên của dải thu nhỏ; mục "Thu nhỏ / Mở rộng" trong menu tray; phím F9. Trạng thái được nhớ trong config (`mini_mode`) — mở app lại vẫn giữ; hình học cửa sổ thường không bị dải thu nhỏ ghi đè (luật chỉ-nhận-≥800×500 sẵn có chặn luôn cỡ mini).
- Nội dung mini: CHỈ bảng (header + đúng 3 hàng đầu, render_table tự cắt row_count=3), không topbar/bộ lọc/phân trang/panel/toast. Cỡ cửa sổ: giữ bề rộng hiện tại, cao 108px (header 22 + 3×26 + đệm).
- Độ trong suốt: egui 0.29 không có ViewportCommand cho opacity → Windows làm thẳng bằng Win32 layered window: `tray::set_window_opacity(0.65)` (WS_EX_LAYERED + SetLayeredWindowAttributes LWA_ALPHA, thread riêng chờ HWND tối đa ~5s, log `window opacity 0.65 -> set ok=...`); thoát mini đặt lại 1.0. Ngoài Windows là no-op (mini vẫn chạy, nền đặc).
- Kiểm chứng tại VM: cargo test --release 62/62 PASS; self-test stub OK; windows-gnu check 0 lỗi; GUI smoke Xvfb với config mini_mode=true: cửa sổ mở thẳng dạng dải — header + đúng 3 hàng + nút Mở rộng (shots/v0213-smoke-mini-2.png). Opacity là code Windows-only, CHƯA kiểm chứng runtime trên máy chủ — bằng chứng phân xử là dòng log `window opacity ...` trong nh-logs.log.

## 26. Điều tra "có req lỗi mà không thấy toast" + toast dự phòng theo diff (2026-12-09)
- Chủ báo 2026-12-09 22:30: có request lỗi (final_error) mà không thấy toast nhảy lên.
- Điều tra: (1) đọc lại toàn đường toast phía app — SSE RequestLogged → grouper → push_toast → render_toasts: đúng, không có điểm rơi; repaint khi có event có đủ (sse.rs). (2) Đọc code daemon ĐANG CHẠY trên Lenovo qua bridge (không phải bản sao local): http_proxy/atom.py:101 lambda bóc `ev.get("data")` trước khi broadcast; payload có `outcome_category` (bảng SSE_REQUEST_LOGGED_DEFAULTS trong logs_filter_spec) — hình dạng dây khớp app. (3) Probe bắt dây thật bằng repo_test trên Lenovo: repo_test chạy quá lâu làm bridge nghẽn ~15 phút, file kết quả không hề được tạo; đã xoá sạch file probe khỏi repo Lenovo sau khi bridge hồi. KẾT LUẬN TRUNG THỰC: chưa bắt được bằng chứng dây thật tại khoảnh khắc lỗi; hai đầu đều "đúng trên giấy". Điểm mù còn lại: trạng thái SSE tại máy chủ lúc đó (nếu SSE đứt, toast chết theo vì toast CHỈ đi đường SSE — trong khi poll dự phòng 10s vẫn tải dữ liệu nên bề ngoài app vẫn "sống") và khả năng cửa sổ đang ở tray khi toast nổ (toast là thẻ trong cửa sổ, không phải Windows toast gốc — lệch đã ghi từ M4).
- Vá theo hướng hết-phụ-thuộc: thêm đường toast DỰ PHÒNG theo DIFF lần tải — mỗi lần tải trang 1 thành công, final_error nào có request_id CHƯA từng thấy ở trang 1 lần tải trước sẽ được nạp vào cùng bộ gộp toast (`feed_toast` dùng chung 2 đường, `toasted_ids` chống trùng, bỏ qua lần tải đầu + lần tải ngay sau đổi bộ lọc/chế độ). Đường này chạy cả khi SSE chết hẳn (poll dự phòng là nguồn tải). Thêm log chẩn đoán: mỗi final_error qua SSE ghi `sse final_error <id> (live=.. toast_setting=..)`, mỗi toast bắn ra ghi `toast: single/summary ...` — lần sau có phàn nàn là nhìn log phân xử ngay.
- Kiểm chứng ĐẦU-CUỐI tại VM (stub có thêm cờ __control inject_error cho mục đích này): tắt SSE của stub (sse_fail=true, topbar hiện "Mất kết nối") → mở app, baseline 5 dòng KHÔNG toast (đúng luật bỏ qua lần đầu) → bật inject_error → chu kỳ poll kế tiếp nạp dòng lỗi mới → thẻ toast "Lỗi cuối mới · 23:02:39 · Claude Code · Upstream 502" hiện ở góc phải dưới PURE bằng đường diff (shots/v0213-smoke-toast-a-baseline.png và v0213-smoke-toast-b-diff.png). cargo test 62/62, self-test OK, windows-gnu check 0 lỗi.

### 25.1 Mini v2 — chủ sửa thiết kế (2026-12-09 22:56)
- Chủ xem ảnh smoke mini v1 và sửa: "hide hết tất cả, ko còn gì chỉ có 3 row trong bảng" — v1 còn header + nút Mở rộng là THỪA.
- Mini v2: cửa sổ TẮT trang trí (ViewportCommand::Decorations(false) — mất cả thanh tiêu đề), panel không khung, bảng bỏ hẳn header; cửa sổ cao đúng 80px = 3 hàng. Không còn bất kỳ chữ/nút nào khác trên dải.
- Hệ quả phải bù: không còn nút để bung ra và không còn thanh tiêu đề để kéo → bung ra bằng DOUBLE-CLICK lên dải / phím F9 / menu tray; di chuyển cửa sổ bằng kéo chuột ngay trên dải (StartDrag khi nhấn chuột). Click thường lên hàng ở mini bị vô hiệu (không mở chi tiết nữa) để không xung đột kéo/double-click.
- Kiểm chứng: build sạch, test 62/62, windows-gnu check 0 lỗi, self-test OK; GUI smoke: dải chỉ còn đúng 3 hàng, không header không nút (shots/v0213-smoke-mini2-2.png). Tắt trang trí + opacity là đường Windows — hiệu lực runtime vẫn chờ máy chủ xác nhận như §25 đã ghi.

### 25.2 Cứng hoá opacity + về phàn nàn "nền transparency chưa" (2026-12-09 23:01)
- Chủ xem ảnh smoke mini và nói nền chưa trong suốt. Làm rõ: ảnh smoke chụp trên giàn Linux Xvfb KHÔNG có compositor — không thứ gì trong suốt được ở đó; opacity 65% là hiệu ứng Windows runtime (layered window), và v0.1.13 chưa phát hành nên máy chủ chưa hề chạy đường code này. Bằng chứng phân xử sau phát hành: 3 dòng log `window opacity 0.65 -> set ok=1`.
- Nhân dịp này cứng hoá luôn một cuộc đua thật: set_window_opacity áp ngay khi thấy HWND, trong khi lệnh Decorations(false) được winit xử lý ở frame kế tiếp và có thể ghi lại style cửa sổ sau đó → nay hàm áp opacity 3 nhịp (0/+250/+750ms) để nhịp cuối luôn thắng.

### 26.1 Lỗi nút × trên toast: vừa tắt vừa mở chi tiết (2026-12-09)
- Chủ phàn nàn 2026-12-09 23:01: bấm × trên thẻ toast lỗi thì toast tắt NHƯNG bảng chi tiết cũng mở ra — "mở bảng chi tiết khi bấm tắt chi vậy??". Lỗi có cả ở các bản đã phát hành (render_toasts không đổi từ khi có toast).
- Gốc rễ: thẻ toast gắn `.interact(Sense::click())` lên response của CẢ Frame, còn nút × là widget con nằm trong frame đó. egui không tự "nuốt" click giữa hai interactable chồng nhau — cả nút × lẫn response của thẻ cùng nhận `clicked()` trong một frame: nút × set dismiss, response của thẻ set open_id + dismiss → vừa tắt vừa mở.
- Sửa: cờ `dismiss_only` — nút × bấm thì chỉ tắt, response của thẻ bỏ qua cú click đó. Bấm vào thân thẻ vẫn mở chi tiết như thiết kế ("Nhấn để mở chi tiết").
- Kiểm chứng: build sạch, cargo test 62/62, windows-gnu check 0 lỗi, self-test OK. (Tương tác click là hành vi runtime egui — đã sửa theo đúng cơ chế đã đọc, xác nhận cuối ở bản phát hành.)

### 26.2 Toast thành CỬA SỔ RIÊNG nổi trên mọi cửa sổ (2026-12-09)
- Chủ bắt lỗi thiết kế tận gốc 2026-12-09 23:08: "toast này sao nằm trong cửa sổ chương trình à??? vậy toast làm gì" — ĐÚNG: toast là thẻ vẽ trong cửa sổ chính (lệch đã ghi nhận từ M4) thì app ở tray/bị cửa sổ khác che = không thấy gì; đó cũng là lời giải thích hợp nhất cho phàn nàn "không thấy toast" ở §26 (kể cả khi đường SSE hoàn hảo).
- Làm lại: toast là viewport phụ của egui (show_viewport_immediate) — cửa sổ thật riêng: không trang trí, always-on-top, with_active(false) (không cướp focus), neo góc phải-dưới của màn hình chính theo monitor_size, kích thước theo số thẻ. Bấm thẻ = hiện cửa sổ chính bằng Win32 (kể cả đang ở tray) + mở chi tiết; bấm × = chỉ tắt (giữ sửa §26.1). ToastCard thêm mốc `created`, thẻ TỰ HẾT HẠN sau 10 giây (đúng chất toast; trước đây thẻ nằm chờ bấm tắt vô hạn), app hẹn frame 500ms khi còn toast để hết hạn đúng giờ kể cả cửa sổ chính đang rảnh. render_toasts cũ (trong cửa sổ) bị xoá hẳn; cửa sổ toast được gọi ngay sau handle_keys nên chạy ở mọi chế độ kể cả mini.
- Kiểm chứng đầu-cuối tại VM (Xvfb, stub phát final_error qua SSE): ảnh 1 — thẻ toast hiện ở góc phải-dưới của MÀN HÌNH (tràn ra ngoài cả biên cửa sổ chính 1440px, neo theo màn 1600×900), cửa sổ chính không chứa thẻ nào; ảnh 2 chụp sau 11s — cửa sổ toast đã tự đóng, SSE LIVE xanh (shots/v0213-smoke-toastwin-1.png, v0213-smoke-toastwin-2-expired.png). cargo test 62/62, self-test OK, windows-gnu check 0 lỗi. Hành vi always-on-top/focus trên Windows thật vẫn là phần chủ xác nhận ở bản phát hành.

## 27. Phát hành v0.1.13 (2026-12-10)
- Chủ duyệt "Cắt v0.1.13 luôn" 2026-12-10 00:24 +07 (sau khi làm rõ ảnh test toast ≠ ảnh mini; bề ngang mini giữ nguyên theo cửa sổ, chủ không yêu cầu thu hẹp thêm).
- Push qua Git Data API: base 1dcc0fc (v0.1.12) → tree 9440d473 → commit e9fee8ae; main + tag v0.1.13 cùng trỏ tới đó. Files: Cargo.lock, Cargo.toml, M1-REPORT.md, src/app.rs, src/config.rs, src/tray.rs.
- CI: completed/success (poll try 8). Release: https://github.com/ngohuunam/nh-logs/releases/tag/v0.1.13 — asset nh-logs-v0.1.13-windows-x64.exe, 4.013.056 bytes.
- Nội dung bản: mini mode v2 (§25, §25.1, §25.2), toast cửa sổ riêng + hết hạn 10s (§26.2), toast dự phòng từ diff trang 1 + log chẩn đoán (§26), sửa nút × toast (§26.1).
- Chờ chủ xác nhận runtime trên Windows thật: (1) mini — dải chỉ 3 hàng, trong suốt 65% (log `window opacity 0.65 -> set ok=1` ×3), kéo để di chuyển, double-click/F9 bung ra; (2) toast — cửa sổ riêng nổi góc màn hình khi có lỗi cuối, kể cả app ở tray; log `sse final_error...`/`toast: single|summary...` cho biết đường nào bắn; (3) nút × toast chỉ tắt; (4) các điểm treo cũ: X thu tray, chớp khởi động, cột Đường đi đủ chữ, bảng đứng yên khi có record mới.

## 28. v0.1.14 — sửa tooltip dọc + cuộn bị kéo ngược (2026-12-10)
Hai lỗi chủ bắt trên bản v0.1.13 chạy thật, đều tái hiện được tại VM bằng xdotool (điều khiển chuột thật vào app dưới Xvfb — bộ công cụ dựng ở ~/workspace/tools/xdotool/):

### 28.1 Tooltip bảng bị kẹt thành cột dọc (chủ chụp 16:19)
- Triệu chứng: hover ô Đường đi, tooltip chứa đường đi đầy đủ hiện thành một dải hẹp ~55px, chữ wrap từng ký tự ("XIN/G-/5 (5xx) -> ...") kéo dài qua nhiều hàng.
- Gốc rễ: tooltip cũ dùng `egui::show_tooltip_at_pointer` với MỘT id chung "table-tip" cho mọi ô. Area của egui nhớ kích thước tooltip lần trước theo id đó, còn Label thì wrap theo đúng bề rộng đang nhớ — vòng lặp tự khố: một lần hover ô sát mép phải màn hình (vùng trống còn ~30px) làm kích thước nhớ tụt xuống ~55px, từ đó MỌI tooltip đều wrap ở 55px và không bao giờ phình lại được.
- Sửa: bỏ hẳn show_tooltip_at_pointer cho bảng; tooltip TỰ SƠN bằng layer painter (như mọi thứ khác trong bảng từ v0.1.8): đo galley bằng font thật với wrap tối đa 520px, vẽ nền popup + viền theo visuals, neo dưới-phải con trỏ, lật phía khi chạm mép màn hình. Không còn trạng thái kích thước nào để kẹt.
- Kiểm chứng: hover ô Đường đi (kể cả sau khi hover ô Tokens sát phải trước) — tooltip hiện đúng bề rộng tự nhiên, 2 dòng gọn (shots/v0214-verify-tooltip-crop.png, v0214-s2-tooltip-crop.png).

### 28.2 Cuộn chuột bị kéo ngược lên đầu (chủ báo 16:12)
- Triệu chứng: cuộn xuống xem các row dưới, "1 lúc" sau chương trình tự cuộn lại lên đầu, không xem được row dưới.
- Tái hiện tại VM (stub 60 dòng, page 50): click 1 hàng → đóng panel → cuộn 12 nấc. Bản cũ: view chỉ xuống được vài hàng rồi đứng yên quanh hàng đã chọn (16:09:12) dù đã cuộn 12 nấc (~900px). Không click hàng nào trước thì cuộn bình thường — khớp thói quen dùng thật của chủ (hay bấm xem chi tiết rồi cuộn tiếp).
- Gốc rễ: trong render_table, hàng đang chọn được gọi `resp.scroll_to_me(Some(Center))` ở MỌI frame. Ý định gốc là "đưa hàng chọn vào tầm mắt" khi điều hướng bằng phím, nhưng viết thành neo vĩnh viễn: chừng nào còn một hàng đang chọn (chọn không bị xoá khi đóng panel), mọi cố gắng cuộn đều bị kéo ngược về hàng đó — hàng chọn thường ở gần đầu trang nên nhìn như "tự cuộn lên đầu".
- Sửa: cờ `reveal_selected` — chỉ phím ↑/↓ mới đặt cờ, render_table tiêu thụ cờ trong đúng một frame rồi xoá. Click chuột không đặt cờ (hàng đã ngay dưới con trỏ), tải lại dữ liệu không đặt cờ.
- Kiểm chứng: cùng kịch bản tái hiện sau khi sửa — view nằm sâu ở các dòng 14:xx (cách đầu ~35 dòng) và đứng yên sau 3,5s (diff pixel vùng bảng = None; shots/v0214-s3-scrolled-crop.png). cargo test 62/62, self-test OK, windows-gnu check 0 lỗi.
- Hạ tầng test kèm theo: stub thêm biến môi trường STUB_ITEMS=N nhân bản dòng phục vụ test cuộn (mặc định giữ nguyên 5 dòng cho self-test).

### 28.3 Phát hành v0.1.14 (2026-12-10)
Chủ duyệt cắt 16:30. Push qua Git Data API: base v0.1.13 `e9fee8a`, tree `a9dd958b`, commit `4cd043e2619a171f890247e4402bfa9c8cbf92ae`; main + tag v0.1.14 cùng trỏ tới đó. CI completed/success (poll try 8). Release: https://github.com/ngohuunam/nh-logs/releases/tag/v0.1.14 — asset `nh-logs-v0.1.14-windows-x64.exe`, 4.014.080 bytes. Chờ chủ xác nhận runtime: tooltip ô Đường đi/Tokens hiện đủ rộng, cuộn xuống xem các row dưới không bị kéo ngược sau khi đã bấm chọn một hàng.

## 29. v0.1.15 — nút X không ẩn: gốc rễ là cache cờ VISIBLE của winit (2026-12-10)
Chủ báo 19:28 bấm X không tắt/không ẩn/không thu tray (bản v0.1.14, 1 icon tray, đúng version). Log chủ gửi 21:16–21:19 phân xử dứt điểm:
- Tray Show chạy (win32 show OK, restored from off-screen start, shown).
- Bấm X 6 lần: cả 6 lần chỉ có dòng `window hidden (close -> tray)` của handler egui — KHÔNG một dòng `win32 subclass:` nào. Tức (a) subclass comctl32 không chặn được message nào, và (b) handler egui có chạy, có gửi Visible(false), mà cửa sổ không ẩn.
- Kèm theo: mini mode ON/OFF qua tray chạy, `window opacity 0.65 -> set ok=1` — **transparency 65% đã xác nhận chạy trên Windows thật của chủ** (điểm treo từ v0.1.13 khép lại).

### Gốc rễ (b) — đọc tận source winit 0.30.13
`Window::set_visible` đi qua `WindowState::set_window_flags` (platform_impl/windows/window_state.rs:187): tính `diff = old_flags ^ new_flags`, **diff rỗng thì return, không gọi ShowWindow**. Cờ VISIBLE trong cache của winit lệch thực tế vì app hiện cửa sổ bằng ShowWindow thô ở thread pump (tray Show) — cache vẫn "ẩn" trong khi cửa sổ đang hiện → lệnh Visible(false) khi bấm X cho diff rỗng → no-op vĩnh viễn. Chuỗi lệch: tạo ẩn (cache ẩn) → post_rendering set_visible(true) (cache hiện) → watcher SW_HIDE thô → frame đầu Visible(false) (cache ẩn, khớp) → tray Show thô (hiện thật, cache ẩn — LỆCH) → X: Visible(false) no-op. Giả định v0.1.7 "egui tự đồng bộ trạng thái hiển thị từ winit mỗi frame" là sai: winit không bao giờ đọc lại thực tế.
### Gốc rễ (a)
Không xác định được ok=0 hay gắn nhầm (log chủ dán thiếu dòng install), nhưng hành vi chứng minh proc không nằm trong chuỗi message. Không giữ cơ chế không kiểm chứng được nữa.

### Sửa v0.1.15
1. **Ẩn cũng đi đường thô như hiện**: `tray::hide_main_window()` (find_main_hwnd + ShowWindow(SW_HIDE) + log `win32 hide: ...`). Handler egui khi close_requested: CancelClose + hide thô + Visible(false) (giữ để cache khớp). Handler này đã chứng minh nhận đủ mọi cú bấm X trong log chủ.
2. **Đồng bộ cache khi hiện**: TrayAction::Show/OnlyErrors gửi thêm Visible(true) — trên cửa sổ đang hiện chỉ là ShowWindow(SW_SHOW) thừa, không chớp, nhưng cache về "hiện" nên cả lệnh ẩn egui sau đó cũng ăn.
3. **Subclass đổi cơ chế**: bỏ comctl32 SetWindowSubclass, thay bằng tráo window proc cổ điển SetWindowLongPtrW (user32 thuần) + CallWindowProcW chuyển tiếp cho proc gốc winit; installer đọc lại GWLP_WNDPROC và log `close subclass install (longptr): hwnd=... prev=... verified=0/1` — gắn xong là có bằng chứng proc nằm trên cửa sổ.
Hai đường ẩn độc lập (subclass chặn từ SC_CLOSE, handler egui ẩn thô), cả hai đều kết thúc bằng SW_HIDE thô không qua cache winit.
Kiểm chứng tại VM: build sạch, cargo test 62/62, windows-gnu check 0 lỗi, self-test OK. Runtime Windows chờ chủ: bấm X phải ẩn xuống tray ngay; log phân xử: `win32 subclass: close -> hidden to tray` (đường subclass ăn) hoặc `win32 hide: ShowWindow SW_HIDE` + `window hidden (close -> tray)` (đường handler ăn) — đường nào cũng được, miễn cửa sổ ẩn.

### 29.1 Phát hành v0.1.15 (2026-12-10)
Chủ duyệt cắt 21:23. Push qua Git Data API: base v0.1.14 `4cd043e`, tree `b210a3f3`, commit `1d5e37d1bf98c3e00e4f955276948a89717b46fb`; main + tag v0.1.15 cùng trỏ tới đó. CI completed/success (poll try 10). Release: https://github.com/ngohuunam/nh-logs/releases/tag/v0.1.15 — asset `nh-logs-v0.1.15-windows-x64.exe`. Chờ chủ xác nhận runtime: bấm X ẩn xuống tray ngay; log phân xử đường nào ăn (`win32 subclass: close -> hidden to tray` / `win32 hide: ShowWindow SW_HIDE`) và dòng install `verified=1`.

## 30. v0.1.16 — tự cập nhật từ GitHub Releases (2026-12-10)
Chủ yêu cầu 21:32: "thêm tính năng cập nhật khi bấm cập nhật đi cho đỡ mất công tải". Repo private nên cần xác thực; chủ chốt 21:35: **token dán một lần trong Cấu hình** (không chuyển repo public, không nhúng token vào exe).
- `src/update.rs` mới: `check_latest` (GET /repos/ngohuunam/nh-logs/releases/latest, Bearer token, so tag với CARGO_PKG_VERSION), `download` (Accept octet-stream, stream theo chunk + % tiến độ, kiểm đủ bytes), `apply_and_restart` (đổi tên exe đang chạy → *.old.exe, đưa exe mới vào đúng tên cũ, spawn bản mới, exit; lỗi giữa chừng thì gỡ lại exe cũ), `cleanup_old` dọn *.old.exe lúc mở app. File tạm tải về cùng thư mục exe để đổi tên không qua ổ khác.
- Config thêm `github_token` (serde default rỗng); Cấu hình có ô nhập password + hướng dẫn tạo fine-grained PAT (chỉ repo nh-logs, Contents: Read-only).
- UI: nút Cập nhật cuối topbar, trạng thái Idle/Checking/UpToDate/Available(tag)/Downloading(%)/Failed(lỗi, hover xem chi tiết, bấm thử lại). Mở app tự kiểm tra lặng lẽ một lần (chỉ nổi nút "⬆ Có bản vX — cập nhật" khi có bản mới; chưa có token thì im lặng). Bấm Cập nhật khi chưa có token → mở Cấu hình + báo rõ.
- Log: `update: vX available`, `update: downloading ...`, `update: downloaded, applying + restart`, `update applied: ... -> restart`, các dòng failed kèm lý do.
Kiểm chứng tại VM: build sạch, cargo test 63/63 (thêm test so version), windows-gnu check 0 lỗi, self-test OK, GUI smoke thấy nút Cập nhật trên topbar (shots/v0216-update-topbar-crop.png). Chưa kiểm chứng được tại VM: tải thật từ GitHub private (cần token của chủ) + thay exe/khởi động lại trên Windows — chờ chủ dán token và bấm thử khi có bản kế tiếp (hoặc hạ version giả lập không làm được vì so với bản đang chạy; cách test thật đầu tiên là lần phát hành sau v0.1.16).

### 30.1 Phát hành v0.1.16 (2026-12-10)
Chủ duyệt cắt 21:46. Push qua Git Data API: base v0.1.15 `1d5e37d`, tree `0178bb4c`, commit `c95a83e43dd4cb50e78bac66047222d937ab900d`; main + tag v0.1.16 cùng trỏ tới đó. CI completed/success (poll try 11). Release: https://github.com/ngohuunam/nh-logs/releases/tag/v0.1.16 — asset `nh-logs-v0.1.16-windows-x64.exe`. Đây là bản cuối chủ tải tay; chờ chủ: (1) xác nhận nút X ẩn tray ở v0.1.15/16, (2) dán token GitHub vào Cấu hình, (3) lần cập nhật thật đầu tiên khi có bản sau.

## 31. v0.1.17 — token GitHub dán xong vẫn báo chưa có (2026-12-10)
Chủ báo 22:14: đã dán token nhưng bấm Cập nhật vẫn báo chưa có token. Đọc code: đường lưu/nạp token đúng (TextEdit sửa thẳng cfg, save ghi cả struct, sync_persisted_state không xoá trường này, load có serde default). Hai khả năng còn lại đều là bẫy giao diện của chính app: (1) Cấu hình có HAI ô password cạnh nhau — "Admin token" (không bao giờ được gửi đi) ngay trên "Token GitHub (cập nhật)" — dán nhầm ô là app báo chưa có token; (2) dán xong không bấm Lưu rồi khởi động lại app trước khi có lần tự-lưu nào khác — token chỉ nằm trong RAM, mất.
Sửa v0.1.17: bỏ hẳn ô Admin token khỏi Cấu hình (trường config giữ nguyên để tương thích file cũ); token GitHub tự lưu xuống đĩa ngay khi ô nhập đổi (shadow saved_github_token, log `github token saved from settings`), không cần nhớ bấm Lưu; câu báo lỗi chỉ rõ tên ô; HTTP 404 từ GitHub dịch thành hướng dẫn kiểm tra quyền token (GitHub giấu repo private bằng 404 khi token không có quyền).
Kiểm chứng tại VM: build sạch, test 63/63, windows-gnu check 0 lỗi.

### 31.1 Phát hành v0.1.17 (2026-12-10)
Chủ duyệt cắt 22:17. Push qua Git Data API: base v0.1.16 `c95a83e`, tree `994e7788`, commit `254d5540831099863638ad301b3fc4cedf1de669`; main + tag v0.1.17 cùng trỏ tới đó. CI completed/success (poll try 10). Release: https://github.com/ngohuunam/nh-logs/releases/tag/v0.1.17 — asset `nh-logs-v0.1.17-windows-x64.exe`. Đây đồng thời là bài test thật đầu tiên của nút Cập nhật (từ v0.1.16 lên, nếu token đã dán đúng ô). Vẫn chờ chủ xác nhận: nút X ẩn tray, cập nhật một-bấm chạy trọn vòng.

## 32. v0.1.18 — toast vẽ cửa sổ to giữa màn hình mỗi lần hiện (2026-12-11)
Chủ báo 13:41: mỗi lần toast lỗi hiện là vẽ một cửa sổ to giữa màn hình rồi thu nhỏ xuống góc tray. Gốc rễ trong thiết kế v0.1.13: render_toast_window chỉ show viewport khi có toast; hết toast (hết hạn 10s) hàm return sớm → eframe huỷ cửa sổ toast; toast kế tiếp tạo cửa sổ MỚI, và trong nhịp tạo đó Windows/DWM vẽ cửa sổ ở dạng mặc định trước khi vị trí/kích thước góc phải-dưới được áp — chớp to giữa màn hình mỗi lần.
Sửa: viewport toast show MỖI frame để tồn tại thường trực; builder luôn with_visible(false) (tạo ẩn ngay từ đầu, một lần duy nhất lúc mở app); hiện/ẩn bằng ViewportCommand::Visible, lệnh OuterPosition/InnerSize gửi TRƯỚC lệnh Visible(true) trong cùng đợt lệnh nên cửa sổ xuất hiện ngay tại góc với đúng cỡ. Cờ toast_visible theo dõi trạng thái, log `toast window show/hide` mỗi chuyển trạng thái. Lưu ý đã kiểm chứng trong source egui 0.29.1: patch() so visible với active (bug upstream) — cả hai đều false trong builder toast nên không sinh lệnh Visible chen vào.
Kiểm chứng tại VM: build sạch, test 63/63, windows-gnu check 0 lỗi. GUI smoke Xvfb (stub phát final_error qua SSE): toast hiện đúng góc phải-dưới màn hình từ trạng thái ẩn (shots/v0218-toast-show.png), sau 10s tự ẩn sạch (shots/v0218-toast-hidden.png). Nhịp chớp giữa màn hình là timing Windows/DWM, giàn Xvfb không tái hiện được — bản sửa loại bỏ hẳn cơ chế tạo/huỷ cửa sổ gây chớp; xác nhận cuối trên máy chủ.

### 32.1 Phát hành v0.1.18 (2026-12-11)
Chủ duyệt cắt 13:58. Push qua Git Data API: base v0.1.17 `254d554`, tree `dadbf290`, commit `f4cf6f9f94754d3049093d09304eae49e1b03dca`; main + tag v0.1.18 cùng trỏ tới đó. CI completed/success (poll try 10). Release: https://github.com/ngohuunam/nh-logs/releases/tag/v0.1.18 — asset `nh-logs-v0.1.18-windows-x64.exe`. Chờ chủ xác nhận trên máy thật: toast hiện thẳng ở góc, không còn chớp cửa sổ to giữa màn hình.

## 33. v0.1.19 — chữ Hán trong thông báo lỗi vẽ thành "?" (2026-12-11)
Chủ gửi ảnh 14:29: panel chi tiết, thông báo lỗi provider TQ hiện "????????????? (request id: ...)" ở cả banner lẫn attempt. Gốc rễ: bộ font nhúng (Inter + GeistMono) không có glyph CJK, egui vẽ ký tự thay thế "?".
Sửa (src/fonts.rs): nạp font CJK hệ thống lúc khởi động làm fallback cuối chuỗi cho cả Proportional lẫn Monospace — không nhúng font CJK vào binary (10–20 MB). Thứ tự ứng viên theo kích thước nhỏ trước để tiết kiệm RAM: simhei.ttf (~9,7 MB) → msyh.ttc → Deng.ttf → simsun.ttc → msjh.ttc (Windows), NotoSansCJK-Regular.ttc / wqy-microhei.ttc (Linux). epaint/ab_glyph đọc .ttc qua FontData.index (mặt 0) — đã kiểm chứng trong source epaint-0.29.1 (try_from_vec_and_index). Log `cjk fallback font: <path|none found>` lúc mở app.
Kiểm chứng tại VM: build sạch, test 63/63, windows-gnu check 0 lỗi. GUI smoke Xvfb với stub trả final_error_message tiếng Trung: banner hiện đúng "上游服务暂时不可用，请稍后重试 (request id: abc123)" (shots/v0219-cjk-crop.png). Trên Windows sẽ nạp SimHei/YaHei của máy chủ — xác nhận cuối ở máy thật qua dòng log.
Bổ sung cùng ngày theo câu hỏi của chủ (chữ Nhật/Hàn/các hệ chữ khác): fallback mở rộng thành 4 nhóm, mỗi nhóm nạp font hệ thống đầu tiên tìm thấy — CJK (SimHei/YaHei/Deng/SimSun/JhengHei/NotoSansCJK), JP (YuGothR/meiryo/msgothic), KR (malgun/gulim), Scripts (Segoe UI trên Windows — Hy Lạp/Cyrillic/Do Thái/Ả Rập/Thái; NotoSans/DejaVu trên Linux). Log từng nhóm `fallback font <nhóm>: <path|none found>`. Smoke Xvfb với lỗi mẫu 4 hệ chữ: "上游不可用 · サービス利用不可 · 서비스를 사용할 수 없음 · Недоступно" hiện đủ (shots/v0219-multilang-crop3.png). Emoji màu không hứa: ab_glyph không vẽ được emoji màu của Segoe UI Emoji.

### 33.1 Phát hành v0.1.19 (2026-12-11)
Chủ duyệt cắt 14:35. Push qua Git Data API: base v0.1.18 `f4cf6f9`, tree `94afb588`, commit `b948d1a3ad5e3ad16057cbc5ce3d5c6ade26e7e3`; main + tag v0.1.19 cùng trỏ tới đó. (Giữa chừng exec bị service restart cắt ngang sau khi bump+build, trước commit/push — kiểm tra trạng thái rồi chạy tiếp, không trùng.) CI completed/success (poll try 11). Release: https://github.com/ngohuunam/nh-logs/releases/tag/v0.1.19 — asset `nh-logs-v0.1.19-windows-x64.exe`. Chờ chủ xác nhận: lỗi tiếng Trung hiện đúng chữ trên máy thật (log `fallback font CJK: C:\Windows\Fonts\...`).

## 34. v0.1.20 — nút Dịch thông báo lỗi sang tiếng Việt (2026-12-11)
Chủ hỏi thêm translate vì không đọc được tiếng Trung; chọn "chỉ hiện nút Dịch, bấm mới dịch" (không tự dịch). Triển khai: module src/translate.rs gọi endpoint miễn phí translate.googleapis.com/translate_a/single?client=gtx&sl=auto&tl=vi (không API key, tự nhận diện ngôn ngữ; endpoint không chính thức — lỗi thì báo rõ). Nút "Dịch" dưới banner lỗi cuối và dưới lỗi từng attempt trong panel chi tiết; bấm → thread nền → "Bản dịch: ..." hiện dưới bản gốc (giữ nguyên bản gốc), cache theo nội dung trong phiên; lỗi → nút "Dịch lại" + câu lỗi gọn (without_url, không đổ URL percent-encode tràn panel như lần smoke đầu). Chỉ text lỗi provider gửi tới Google khi chủ bấm; Zero-Content giữ nguyên. reqwest thêm feature "socks" để đọc proxy hệ thống. NH_LOGS_TRANSLATE_URL ghi đè endpoint (test/stub).
Kiểm chứng: endpoint thật thử bằng python từ VM — zh-CN → tiếng Việt đúng. Build sạch, test 65/65 (thêm 2 test encode/parse), windows-gnu check 0 lỗi. GUI smoke Xvfb: nút Dịch hiện đúng chỗ; trạng thái lỗi + Dịch lại gọn trong panel; trạng thái Done qua stub dịch cục bộ hiện "Bản dịch: Dịch vụ ngược dòng tạm thời không khả dụng..." (shots/v0220-done-crop.png). Chưa kiểm chứng được: app gọi thẳng Google từ giàn VM — proxy egress của VM dùng CA riêng, rustls không tin (UnknownIssuer); trên máy chủ kết nối thẳng Google với CA công cộng nên không dính. Xác nhận cuối ở máy thật.
Bổ sung cùng ngày theo yêu cầu chủ (thêm Bing + cấu hình endpoint AI): ba nhà cung cấp chọn trong Cấu hình mục "Dịch thông báo lỗi" — Google (mặc định), Bing Translator (luồng web: lấy params_AbusePreventionHelper + IG từ trang translator, POST ttranslatev3; thử thật bằng python từ VM: zh-Hans → tiếng Việt đúng), AI endpoint tương thích OpenAI chat-completions (URL + API key Bearer + model, prompt hệ thống chỉ trả bản dịch giữ mã lỗi/request id; ví dụ chính NH Router). Cấu hình dịch tự lưu khi đổi như token GitHub; cache bản dịch khoá theo nhà cung cấp + nội dung. Kiểm chứng: build sạch, test 67/67 (thêm test parse Bing/AI), windows-gnu check 0 lỗi; smoke Xvfb: AI endpoint qua stub cục bộ dịch trọn vòng (stub nhận đúng payload chat-completions, bản dịch hiện trong panel — shots/v0220-ai-crop.png), mục cấu hình hiện đúng (shots/v0220-settings3-crop.png). Google/Bing gọi thẳng từ app trên giàn VM vẫn vướng CA proxy như đã ghi; xác nhận cuối ở máy chủ.
Bổ sung tiếp cùng ngày (chủ: "thêm protocol response nữa"): endpoint AI hỗ trợ cả hai giao thức OpenAI — Chat Completions (/v1/chat/completions, messages) và Responses (/v1/responses, instructions + input; parse output[].content[] type output_text, hoặc output_text cấp trên). Chọn ở ô "AI giao thức" trong Cấu hình, tự lưu như các trường dịch khác; khoá cache bản dịch gồm cả giao thức. Kiểm chứng: build sạch, test 67/67, windows-gnu check 0 lỗi; smoke Xvfb qua stub Responses cục bộ dịch trọn vòng (shots/v0220-resp-crop.png).
Phát hành v0.1.20 (chủ duyệt "Cắt v0.1.20 luôn" 2026-12-11 15:16): bump đúng một lần, push base b948d1a3 → remote commit 96175158e001da80c9f1bcd26eef0fc7a4145102 (main + tag v0.1.20), CI completed/success (run 21), release https://github.com/ngohuunam/nh-logs/releases/tag/v0.1.20, asset nh-logs-v0.1.20-windows-x64.exe 4.084.736 bytes. Chờ chủ xác nhận runtime: bấm Dịch trên lỗi tiếng Trung thật (Google/Bing/AI), chữ Hán hiện đúng (v0.1.19), toast không chớp giữa màn hình (v0.1.18), vòng cập nhật một-bấm, nút X ẩn tray (v0.1.15).


## 35. Chuẩn hoá tài liệu (2026-12-13)

Rà soát cho thấy SPEC.md còn mô tả thiết kế ban đầu (tokio, cấu hình
TOML) trong khi triển khai dùng thread nền std + mpsc và config JSON;
README chỉ là bản tóm tắt ngắn; chưa có CHANGELOG sau 20 bản phát hành.
Nguyên nhân: báo cáo triển khai được cập nhật từng đợt nhưng SPEC/README
không được rà lại kể từ bản đầu.

Khắc phục: SPEC.md viết lại theo trạng thái triển khai tại v0.1.20
(stack, hợp đồng API/CSRF, giao diện, tính năng native, cấu hình, kiểm
chứng, giới hạn đã biết, quyết định thiết kế); README.md viết đầy đủ
(cài đặt, cấu hình, build, kiểm thử, phát hành); CHANGELOG.md bổ sung
đủ v0.1.0–v0.1.20. Cả ba tài liệu viết theo văn phong kỹ thuật chuyên
nghiệp, không chứa dữ liệu cá nhân. Quy ước từ nay: mỗi bản phát hành
kèm mục CHANGELOG trong cùng luồng bump/commit/push/tag; SPEC và README
được rà soát trong cùng phiên mỗi khi hành vi hoặc stack thay đổi.
M1-REPORT.md là báo cáo triển khai nội bộ, không thuộc bộ tài liệu
phát hành.

## 36. Màn Lượt lệch cột + bấm không mở chi tiết (2026-12-14)

Báo lỗi kèm ảnh chụp v0.1.20 màn Lượt: mọi cột lệch theo độ dài badge client từng hàng; bấm vào hàng không mở panel chi tiết. Nguyên nhân: render_turns vẫn dùng layout ngang của egui (bảng Requests đã vẽ tay từ v0.1.8 nhưng Lượt không được áp cùng luật), và tương tác chỉ nằm ở nút Mở rộng/Chi tiết nhỏ.

Khắc phục: render_turns viết lại vẽ tay trên lưới tọa độ cố định (header + mọi hàng chung mảng xs, clip cứng từng ô, badge nguồn lỗi tại cột cố định, tooltip dùng chung paint_table_tooltip trích từ render_table); bấm cả hàng lượt mở/thu gọn, bấm cả hàng request con mở panel chi tiết. Kiểm chứng: build sạch, test 67/67, smoke Xvfb — cột thẳng hàng (shots/v0221-turns-grid-crop.png), bấm hàng mở rộng (v0221-turns-expanded-crop.png), bấm hàng con mở panel (v0221-child-detail5-crop.png). Lưu ý kiểm chứng: stub thiếu chi tiết cho request con của lượt (404) khiến panel đóng ngay theo đúng luật A4 lỗi; đã bổ sung stub tổng hợp chi tiết cho id req-turn-* (chỉ local). SPEC §4 và CHANGELOG (mục Chưa phát hành) cập nhật cùng phiên.

Phát hành v0.1.21 ngày 2026-12-14 theo lệnh của chủ dự án: bump một lần, CHANGELOG + SPEC + M1-REPORT cùng luồng, commit bc2fe5576e2f8e92fd19387fe98688c071f8c582 trên main + tag v0.1.21, CI success, asset nh-logs-v0.1.21-windows-x64.exe 4.093.440 bytes.

## 37. Tab + panel dính phải + hệ cột + state bền (2026-12-15, chưa phát hành)

Yêu cầu: tab xem log mỗi tab bộ lọc riêng; chi tiết request là panel phải dính liền bảng trái (mở thì bảng thu nhỏ); mockup duyệt trước. Phản hồi mockup: lọc Client bắt gõ client_id nội bộ là lỗi thiết kế; thiếu cột session id; cột cần đánh dấu hiện/tắt và kéo tăng giảm chiều ngang; panel 640px quá khổ. Mockup v3 (panel 460px) được duyệt "ok chốt" 08:42. Bổ sung 08:54: phải có bộ lưu state bền.

Triển khai: state per-tab tách thành struct Tab (bộ lọc, dữ liệu, panel, trang...), NhLogsApp giữ Vec<Tab> và Deref/DerefMut tới tab đang mở để code render cũ không sửa hàng loạt; mọi Msg mang uid tab đích, handler tạm chuyển active sang tab đó rồi trả lại, tab đã đóng thì bỏ kết quả. Panel chi tiết đổi Area overlay 640px thành SidePanel phải resizable, mặc định 460px, kẹp 380–1000, nhớ độ rộng. Hệ cột ColDef cho Requests/Lượt: hiện/ẩn qua menu Cột, kéo mép tiêu đề chỉnh rộng (bấm đúp reset), cột Session hiện mặc định, Turn ẩn; ô vẽ theo id cột thay chỉ số cứng. Dropdown Client theo tên hiển thị từ known_clients ghi nhớ khi tải log (không gọi /api/clients vì endpoint trả token). State bền trong config.json: tabs (chế độ, bộ lọc gồm q, trang, panel_request_id, lượt mở rộng), active_tab, detail_width, req_cols/turn_cols, known_clients; ghi gộp 0,5s + lúc thoát; mở lại khôi phục panel/lượt mở rộng sau lần tải đầu của tab.

Kiểm chứng: build release sạch, test 67/67. Smoke Xvfb stub: thanh tab + tên tự sinh + badge lỗi tab nền (shots/v0222-tabs-1-crop.png), bấm hàng panel dính phải bảng thu nhỏ (v0222-split-crop.png), khôi phục state từ config dựng sẵn — tên tab riêng, lọc Lỗi cuối, panel tự mở đúng request ở độ rộng 520 đã nhớ, cột Model ẩn, Client rộng 170 (v0222-restore1-crop.png), lượt mở rộng tự khôi phục (v0222-restore3-crop.png), menu hiện/ẩn cột (v0222-colmenu2-crop.png), kéo mép cột Client Lượt 118→178px và ghi vào config. Glyph ☰/▾ thiếu trong font nhúng nên nút chỉ ghi "Cột". Chưa xác nhận trên Windows thật; chưa bump/push/tag — chờ lệnh cắt bản.

Bổ sung cùng ngày: chủ chê UI thô, không nhận ra tab (selectable_label phẳng). Thiết kế lại theo mockup v3: palette navy (BG #0B1220, surface #111C33/#16233D, accent #2563EB, danger #DC2626) áp qua Visuals cho mọi widget, bo góc 7–10px; tabbar vẽ tay thẻ bo góc trên, tab đang mở sáng #1B2A47 + vạch xanh 2px, số lỗi chưa xem viên đỏ, nút + viền đứt; chip lọc viên thuốc (Lỗi cuối đỏ, còn lại xanh), gộp hàng preset + kết quả; panel chi tiết nền surface. Smoke: shots/v0222-ui3-crop.png. Tên tab bỏ hậu tố "Tất cả" khi không giới hạn thời gian.

Phát hành v0.1.22 ngày 2026-12-15 theo lệnh của chủ dự án: bump một lần 0.1.21→0.1.22, CHANGELOG + SPEC + M1-REPORT cùng luồng, commit ae6cb5ad4df3804ce020157865af8df971435fa2 trên main + tag v0.1.22, CI completed/success, asset nh-logs-v0.1.22-windows-x64.exe 4.151.808 bytes. Chờ xác nhận chạy thật trên Windows: tab/panel/cột/state khôi phục và giao diện mới.

## 38. Hai chế độ chọn hàng trong bảng Requests (2026-12-15, chưa phát hành)

Trước đây, khi LIVE chèn bản ghi vào đầu bảng, dải chọn giữ nguyên vị trí trong khi panel vẫn hiển thị request cũ. Mỗi tab nay lưu cả chỉ số hàng và `request_id`. Khi nhận `Msg::Logs`, hàm `resolve_selection` xác định lại hàng chọn theo chế độ hiện tại. Các nút trên thanh phân trang đổi chế độ ngay trên dữ liệu đang có. Trường `selection_mode` trong `config.json` lưu lựa chọn dùng chung cho các tab Requests.

- Dính hàng (`sticky_row`, mặc định) tìm lại request theo ID sau mỗi lần tải. Dải màu đậm ẩn khi request rời trang và hiện lại khi mở trang chứa request đó.
- Cố định vị trí (`fixed_pos`) giữ chỉ số hàng. Nếu request ở vị trí đó thay đổi, ứng dụng nạp lại chi tiết cho panel đang mở. Trang ngắn hơn vị trí đã chọn sẽ ẩn dải và giữ chỉ số để dùng lại.

`cargo test --release` đạt 72/72, gồm 5 kiểm thử mới. `cargo build --release` thành công trên Linux. Với `scripts/stub_server.py` và Xvfb, khi LIVE chèn một request vào đầu bảng, Dính hàng theo `req-stub-gate` từ hàng 3 đến hàng 4. Cố định vị trí giữ hàng 3 và panel đổi từ `req-stub-gate` sang `req-stub-recovered`. Vùng chi tiết sau khi tự đổi khớp với kết quả bấm trực tiếp vào hàng mới. Ảnh bằng chứng lưu tại `results/selection-a.sticky_row.png` và `results/selection-a.fixed_pos.png` trong thư mục công việc.

Đã kiểm tra ↑/↓ ở cả hai chế độ, trường hợp hàng 25 chuyển sang trang kế tiếp và trường hợp vị trí 3 trên trang chỉ có một hàng. Chưa kiểm chứng trên Windows thật.

## 39. Lọc nhiều Client theo tab (2026-12-15, chưa phát hành)

Tab lưu `client_ids`, đọc ID đơn cũ, rút gọn tên và kiểm tra tập cho badge lỗi. Menu checkbox có tìm kiếm và chọn/bỏ theo kết quả khớp. Một trang Requests không lọc (yêu cầu 1.000 dòng) bổ sung danh sách đã nhớ; client chưa gặp trong các trang đã tải có thể chưa hiện.

Requests và Lượt truy vấn song song từng ID, gộp theo thời gian rồi cắt trang. Bỏ kết quả về muộn nếu tập client đã đổi. Facets không lọc client. Cache thiếu số thô hiện —; xuất nhiều ID báo giới hạn. Session trước Model, Đường đi tối thiểu 150px mặc định.

`cargo test --release`: 78/78, gồm 6 test mới. Build release Linux thành công. Xvfb với fixture riêng dựa trên stub: tab cũ lọc Alpha Lab nhưng cấu hình nhớ 15 client. `results/client-a.open.png` và `client-a.tooltip.png` có menu và tên dài rút gọn. `client-a.two.png` có Alpha Lab và Beta Lab, 8 dòng, cache 75,1%, chi phí 100.000đ. `client-a.turns.png` có cả hai client. Ảnh chụp trước khi thêm chặn phản hồi cũ; đã chạy lại test sau thay đổi. Chưa xác minh tooltip bật lên (ảnh không hiện tooltip), thao tác tìm/chọn hàng loạt, daemon thật và Windows.


### Phát hành v0.1.23 (2026-12-15)

Gộp hai đợt qua NH Harness: selection-a (hai chế độ chọn hàng,
verdict SPEC/QUALITY PASS, 72/72) và client-a (lọc nhiều client +
Session trước Model + Đường đi hẹp, verdict PASS sau monitor kế
nhiệm client-b, 78/78). Owner duyệt render, ra lệnh cắt bản
15:05 +07. Bump một lần 0.1.22→0.1.23, CHANGELOG chốt v0.1.23,
push base ae6cb5ad bằng nh-logs-push.py, commit/tag
0bc94656140b99e46e280dc0cdab7356cbb28646, CI run 49494111640
completed/success, asset nh-logs-v0.1.23-windows-x64.exe
4.193.792 bytes, sha256
4681c0bafc57a82a3a1b6fc756894ffa45d3ab65c20cc8f307c3c7803fb35d00.
Chưa xác nhận chạy thật trên Windows.

## 40. Tự làm mới tab nền theo LIVE (2026-12-15, chưa phát hành)

Trước đây `request_logged` chỉ tải lại tab đang mở; tab đã tải một lần
có thể hiện dữ liệu cũ khi mở lại. Trong `src/app.rs`, mỗi tab nay giữ
cờ `dirty` và mốc tải nền riêng. Khi LIVE chạy, xét kết quả và tập
Client, ưu tiên làm mới nếu sự kiện thiếu thông tin. Mỗi sự kiện xét
tải các tab nền cũ, không quá một lần/10 giây/tab. Chuyển sang tab còn
`dirty` (kể cả khi đóng tab bên cạnh đang mở) tải ngay, giữ truy vấn,
trang, panel và lượt mở rộng. Chỉ mở tab mới xoá số đỏ của tab nền.
Tắt LIVE hoặc tạm dừng chặn đánh dấu và tự tải; khi chạy lại xét các
cờ còn tồn. Tab đang mở giữ điều kiện trang 1, ô tìm trống và luật pill.

Tải nền dùng truy vấn của tab đích, không cập nhật health toàn cục.
Kết quả bảng và facets phải đúng uid và thế hệ tải. Lỗi tải giữ lại
cờ cũ. Khi SSE dồn dập hơn HTTP, các lần tự tải đang chờ được gộp lại:
hiện kết quả vừa về trước khi tải bù, không bỏ liên tục mọi phản hồi.

Kiểm chứng Linux: `cargo test --release` 85/85 (7 test mới),
`cargo build --release` thành công. Xvfb với `scripts/stub_server.py`:
đang xem Thành công, Lỗi cuối tải nền 1 dòng; sau khi thêm lỗi bằng
`/__control`, số đỏ tăng từ 1 lên 2. Ctrl+Tab trong khoảng 10 giây
kích hoạt GET ngay, hiện 2 dòng với `req-injected-1` ở đầu và xoá số
đỏ trên Lỗi cuối. Lần thử không chuyển tab ghi nhận hai GET nền cách
nhau khoảng 12 giây. Chưa kiểm chứng trên Windows hoặc daemon thật.

### Phát hành v0.1.24 (2026-12-15)

Tab nền tự cập nhật (tablive-a chết provider, tablive-b kế nhiệm
verdict SPEC/QUALITY PASS, 85/85). Owner ra lệnh cắt 16:14 +07.
Bump một lần 0.1.23→0.1.24, push base 0bc9465, commit/tag
a77cfc5186faaac74361cec163a8cee539a08934, CI run 49505842552
completed/success, asset nh-logs-v0.1.24-windows-x64.exe
4.195.328 bytes, sha256
2d833f9c54e7e13b229b4381e9a0f7872f0e1afd07d544b70fbe3260ba5e04f2.
Chưa xác nhận chạy thật trên Windows.

## 41. Changelog trong cửa sổ ứng dụng (2026-12-15, chưa phát hành)

`src/changelog.rs` nhúng `CHANGELOG.md` bằng `include_str!`. Parser
thuần tách tiêu đề phiên bản, mục con, đoạn và gạch đầu dòng; nối
các dòng bị ngắt trong file và giữ nhãn liên kết dưới dạng chữ.
Nút Changelog cạnh Cấu hình mở `egui::Window` giữa cửa sổ chính,
không tạo viewport mới hay thay đổi vòng đời tray. Khi mở, cuộn một
lần đến đúng tiêu đề `v<CARGO_PKG_VERSION>` có nền nhấn, không kéo
ngược khi người dùng cuộn sang bản khác.

Nếu `changelog_seen_version` khác phiên bản chạy (kể cả khi trường
này chưa có), tự hiện ở giao diện đầy đủ. Đóng bằng × hoặc Esc ghi
phiên bản vào cấu hình; Esc không đóng panel chi tiết bên dưới.

### Phát hành v0.1.25 (2026-12-15)

Changelog trong app (changelog-a chết provider, changelog-b kế
nhiệm verdict SPEC/QUALITY PASS, 88/88). Owner ra lệnh cắt
17:12 +07. Bump một lần 0.1.24→0.1.25, push base a77cfc5,
commit/tag b2c8595111d14140505c24b158795820d8c0df88, CI run
49516245839 completed/success, asset
nh-logs-v0.1.25-windows-x64.exe 4.221.952 bytes, sha256
f618b7651691baae2e52e625594b0aa9eceb4201fa311beeb24a1808b35477d3.
Chưa xác nhận chạy thật trên Windows.

## 42. Chống bão tải lại: cổng gộp tự động 2 giây cho tab đang mở (2026-12-15, chưa phát hành)

Chủ báo 2026-12-15 20:43 +07: "khi nhiều req, log làm treo nh router" —
nhiều request thì nh-logs làm treo NH Router.

### Gốc rễ (đọc code v0.1.25)

Mỗi sự kiện SSE `request_logged` khớp tab đang mở kích hoạt
`start_load()` ngay (đường `LiveAction::Reload` trong `handle_sse`),
không throttle, không gộp ngoài cơ chế tải-bù-khi-xong sẵn có. Một lần
tải tab đang mở gồm: health (`GET /health`) + bảng (`GET
/api/logs/requests` hoặc `/api/logs/turns`, fan-out từng client đã chọn
khi chọn nhiều — chunks tối đa 6 luồng song song trong `api/multi.rs`)
+ facets (`GET /api/logs/facets`, riêng chế độ Requests). Traffic cao =
bão truy vấn dội vào daemon/SQLite từ 100 sự kiện/giây trở lên. Tab nền
đã có throttle 10 giây (v0.1.24); tab đang mở thì không.

### Đã sửa (`src/app.rs`)

- Sự kiện SSE chỉ đánh dấu cần tải lại (`auto_pending`); tải thật qua
  cổng thuần `auto_load_decision`: tối đa 1 lần/2 giây/tab và không tải
  chồng khi lần tải trước chưa xong. Xong mà còn dấu thì tải tiếp một
  lần. Dữ liệu tươi trong vòng ~2 giây.
- Health chỉ đi kèm tải tay trên tab đang mở (nút Tải lại, đổi lọc/trang,
  đổi tab, phím tắt, lần tải đầu lúc khởi động). Tải tự động, poll và tải
  nền không gọi health; facets đi kèm đúng lần tải đã gộp.
- Thao tác tay tải ngay không qua cổng 2 giây; generation guard hiện tại
  giữ nguyên — lần tải tay mới nhất thắng.
- Poll dự phòng khi SSE chết giữ nhịp 10 giây, đi qua cùng cổng gộp.
- Trần tải bảng đồng thời toàn app là 2 (một tải tab đang xem + một tải
  nền/tay kế tiếp). Quá trần thì xếp hàng gộp theo tab; bộ đếm được nhả
  ngay khi kết quả bảng về, kể cả kết quả bị bỏ vì cũ/đã đóng tab.
- Không đổi luật pill/dirty, không đổi throttle tab nền 10 giây, không
  tăng tần suất poll, không sửa daemon.

### Kiểm chứng

- `cargo test --release`: 91/91 PASS (88 cũ + 3 mới: 100 sự kiện trong
  1 giây → tối đa 1 lần tải; đang tải dở không chồng và tải bù sau khi
  qua khoảng giãn; tải tay tải ngay + health chỉ theo tải tay).
- Đo bằng stub đếm GET (`results/stub-throttle-measure.py`, bản sửa của
  `scripts/stub_server.py` để bắn burst 100 `request_logged` giãn 10ms
  theo lệnh điều khiển): cùng một kịch bản, cửa sổ 10 giây. Trước
  (v0.1.25): requests 22, health 22, facets 22. Sau: requests 2, health
  0, facets 2 (100/100 sự kiện tới nơi). Lưu ý cả hai đều có đúng 1
  requests + 1 health + 1 facets của lần tải khởi động cộng thêm 1
  requests của `discover_clients` trước lúc reset đếm.
- GUI chạy dưới Xvfb với stub trong lúc đo: không crash, stderr rỗng.
  Không đổi UI nên không chụp ảnh đối chiếu.
- Chưa xác nhận trên Windows thật và daemon thật: độ trễ tải chậm trên
  daemon thật (đang tải dở lâu) được phủ bởi unit test cổng, không đo
  bằng stub có độ trễ.

### Bổ sung throttle-b (2026-12-15, verdict throttle-a SPEC/QUALITY ISSUE)

- Verdict throttle-a chỉ ra `finish_tab_load` đổi điều kiện tải bù từ
  dirty (`pending` do `finish_load` trả) sang chỉ `auto_pending`, làm
  mất tải bù dirty-only ở các đường không qua `note_auto_event`
  (ví dụ tab nền dirty chuyển sang đang mở/kích hoạt tải, hoặc dirty
  đặt trực tiếp khác đường SSE).
- Đã sửa: `finish_tab_load` nay dùng `pending` thật và gọi
  `Tab::merge_dirty_follow_up(pending, failed)` — khi tải không lỗi,
  dirty tích lũy trong lúc tải hợp nhất thành `auto_pending` và tải bù
  vẫn qua cổng 2 giây/không chồng (`take_auto_load`/`try_auto_reloads`,
  hẹn repaint như cũ). Khi tải lỗi, không hợp nhất (giữ nguyên đường
  lỗi cũ: `finish_load` giữ dirty qua `refreshing_dirty`, không tự tạo
  vòng lặp khi thiếu SSE mới). Không đổi luật pill/dirty, throttle nền
  10 giây, trần đồng thời 2 hay health-theo-tải-tay.
- Kiểm chứng: 3 test khóa mới trong `tab_live_tests` —
  `dirty_only_follow_up_is_not_lost_and_respects_2s_gate`,
  `dirty_only_burst_stays_within_one_per_2s_and_manual_is_immediate`
  (bão 100 dirty-only vẫn ≤1 lần/2 giây; tay tải ngay), và
  `failed_load_keeps_dirty_without_follow_up_loop`.
  `cargo test --release`: 94/94 PASS (91 cũ không đổi + 3 mới; số đo
  stub throttle-a 100 sự kiện/10 giây 22/22/22 → 2/0/2 vẫn giữ nguyên
  vì đường sự kiện chính không đổi — không đo lại stub ở lượt này).
- SPEC mục 3.3 và CHANGELOG (Chưa phát hành > Hiệu năng) đã cập nhật
  hành vi tải bù dirty-only qua cổng 2 giây này.

## 43. Chèn dòng từ payload SSE, không gọi API (2026-12-15, chưa phát hành)

Chủ yêu cầu 2026-12-15 21:38 +07: SSE gửi toàn bộ payload thì không
được gọi API nữa để làm mới dòng; rớt kết nối thì reconnect rồi đối
chiếu một lần, không đối chiếu định kỳ. Daemon NH Router v0.8.24 hiện
gửi 19 trường trong `request_logged`; phía daemon đang được yêu cầu bổ
sung `timestamp`, `client_label`, các trường token
(input/output/cached/cache_write/reasoning), `path_summary`,
`final_error_message`, `limit_usage`, `tags` đúng hình dạng item list.
Đợt này chỉ sửa phía nh-logs; chưa commit/push/bump/tag/release.

### Đã sửa

- `src/models.rs`: `RequestLoggedEvent` nhận đủ trường payload đầy đủ
  (mọi trường serde default, daemon cũ vẫn parse). Timestamp/token giữ
  dạng `Option` để phân biệt vắng mặt với 0 thật; `cache_write` nhận
  alias `cache_write_tokens`; `tags` chịu cả `[{"tag":...}]` lẫn
  `["..."]`. Hàm thuần `is_full_row_payload` (đủ khi có `request_id`,
  timestamp hữu hạn > 0 và ít nhất một trường token hiện diện) và
  `to_row` dựng `LogRequestItem` (total suy ra khi thiếu), thiếu thì
  `None`.
- `src/app.rs`: `Tab::matches_filter_for_insert` chỉ cho chèn khi chắc
  chắn khớp bộ lọc tab ở trang 1 (outcome gồm alias "200"/
  "gate_blocked_only", tập client, leg qua `leg_id` hoặc đoạn
  `path_summary`, loại request; lớp lỗi/cache/tag/triage suy được từ
  payload; giao thức không có bộ lọc tab riêng). `try_insert_live`
  chèn đầu `items`, cắt đuôi theo `page_size`, `total + 1`, chống trùng
  theo `request_id`, không đụng selection/panel. `live_action` thêm
  nhánh `Insert` cho tab đang mở (không chèn khi đang tải dở). Tab nền:
  `try_insert_live_background` chỉ khi đã load trang 1; đã chèn thì giữ
  đếm lỗi chưa xem và không đặt `dirty` thêm, chưa tải trang 1 giữ
  nguyên semantics badge/dirty cũ. Không khớp thì chỉ badge như cũ.
- Payload thiếu trường (daemon cũ): giữ đường throttle 2 giây hiện tại
  làm fallback (`Reload` qua cổng), không hồi quy bão truy vấn.
- Reconnect: `ReconnectTracker` thuần theo dõi Live -> Down -> Live;
  đúng lần nối lại sau một đợt mất kết nối mới đối chiếu API một lần
  cho tab đang mở qua cổng throttle (`request_auto_reload`), chỉ khi
  LIVE bật, không tạm dừng, trang 1, ô tìm trống. Không đối chiếu
  định kỳ; nối đầu và byte tiếp theo không sinh đối chiếu. Poll dự
  phòng 10 giây khi đang mất kết nối giữ nguyên.
- Pill/dirty/toast/selection giữ nguyên; đường diff-toast khi tải mang
  thêm trường để dựng event đầy đủ.

### Stub sửa local trong repo (ghi rõ)

`scripts/stub_server.py` (bản sửa đo lường, mặc định hành vi cũ nguyên
vẹn khi không bật): đếm GET `/api/logs/requests|turns|facets` với
`GET /__control?reset=1` / `?stats=1`; lệnh POST `/__control`
`{"sseins_burst": true, "sseins_burst_count": N}` arm burst phát N
`request_logged` payload ĐẦY ĐỦ giãn 10ms trên stream kế tiếp và giữ
stream mở ~12 giây.

### Kiểm chứng

- `cargo test --release`: 105/105 PASS (94 cũ + 11 mới: dựng item
  đủ/thiếu trường + alias/tags, khớp lọc, chèn cắt đuôi chống trùng,
  fallback khi thiếu, tab nền chỉ chèn sau khi đã load trang 1 và giữ
  badge, giữ `selected_id` hai chế độ ở tầng dữ liệu, cổng lớp lỗi/
  cache/triage, tracker reconnect đúng một lần mỗi đợt mất).
- `cargo build --release`: PASS; `--self-test` trên stub: toàn bộ case
  PASS, gồm case mới `sseins-full-payload-row` (dòng dựng từ payload
  đầy đủ render đủ `In 48,2k | Out 1,2k | Cache 36,2k | 75%`, giờ và
  đường đi `A-1 -> B-1`; payload daemon cũ cho `None`).
- Đo bão sự kiện headless (`results/sseins-headless-measure.py`, kết
  quả `results/sseins-headless-out.json`): tải đầu + reset đếm, nhận
  100/100 sự kiện burst payload đầy đủ, chèn 100, cắt đuôi 55, tổng
  5 -> 105, GET `/api/logs` phát sinh trong lúc nhận = 0. Lưu ý trung
  thực: phép đo này mô phỏng logic chèn bằng Python trên cùng
  payload/stream của stub. Lượt đo GUI Xvfb không chạy được trong VM
  lượt này: tiến trình GUI dừng ngay khi khởi động vì thiếu thư viện
  hệ thống `libxkbcommon-x11.so` (đã thử tải `.deb` để `LD_LIBRARY_PATH`
  nhưng `xkbcommon-dl` vẫn không nạp được); ảnh chụp Xvfb trống không
  được dùng làm bằng chứng dòng chèn. Bộ đếm của stub sống đã được xác
  minh qua `--self-test` (3 GET khi chạy đủ case). Chưa xác nhận trên
  Windows và daemon thật có payload mới; khi daemon gửi payload đầy đủ
  thật, cùng kịch bản stub trên GUI thật phải cho GET `/api/logs` = 0
  trong 10 giây bão sự kiện (trừ tải đầu) và dòng chèn hiển thị đủ
  tokens/đường đi.
- SPEC §3.3/§4, CHANGELOG (Chưa phát hành > Thêm mới) đã cập nhật.


### Bổ sung bundle v0.8.25 (đính chính coordinator 2026-12-15 22:24 +07)

Bản §43 ở trên là đợt phẳng (105/105). Đính chính tới sau đó yêu cầu
parse đúng bundle daemon v0.8.25 (`request` cho bảng Requests,
`prompt` cho bảng Lượt, `session` dòng phiên; fallback throttle chỉ
khi thiếu bundle). Đợt bundle đã sửa tiếp: `RequestLoggedEvent` thêm
`schema_version`/`published_at`/`request`/`prompt`/`session`,
`normalize_with_bundle` chỉ điền trường phẳng đang trống,
`to_row`/`to_turn_row` dùng thẳng bundle, tab Lượt chèn từ `prompt`
chống trùng theo (session_id, turn_id). Kiểm chứng đợt bundle:
`cargo test --release` 111/111 PASS (94 nền + 11 phẳng + 6 bundle),
`sse.rs` thêm test parse block bundle. Đo GUI thật dưới Xvfb (đã bổ
sung `libxkbcommon-x11`/`libxcb-xkb` từ .deb giải nén ở /tmp, ngoài
repo): 20 dòng burst chèn đầu bảng đủ tokens/đường đi, tổng 25
(`results/sseins-shot-burst1_001.png`); GET /api/logs trong cửa sổ
10 giây đo được 6 (vòng 1) và 4 (vòng 2), không đạt 0 tuyệt đối —
ISSUE mở (xem kết quả bổ sung), không kết luận đạt 0. SPEC §3.3 và
CHANGELOG đã cập nhật wording bundle. Chưa kiểm chứng Windows/daemon
thật. Không commit/push/bump/tag/release; không /api/clients; không
đối chiếu định kỳ.


### Truy nguồn GET còn lại (sseins-b, bổ sung §43)

Lượt trước (bundle) đo GUI thật cho 6/4 GET trong cửa sổ 10 giây chưa truy nguồn. Lượt này stub ghi log từng GET `/api/logs` kèm thời điểm tuyệt đối/tương đối, bucket, đường dẫn, cộng vòng đời stream (`sse_open`/`sse_burst_sent`/`sse_close`), mốc đo (`/__control?mark=`, `?reset=1` xoá cả entries) và chế độ hold opt-in (stream giữ mở + keepalive 2 giây, burst giữa stream `sseins_burst_midstream`, đóng chủ động `sseins_hold_close`); mặc định hành vi cũ nguyên vẹn. Kịch bản `results/sseins-b-measure.py` (kết quả `results/sseins-b-measure.json`, ảnh `results/sseinsb-shot-burst1.png`):
- Cửa sổ sạch: chờ tải đầu lắng (idle: seq đứng yên qua các lần kiểm cách 6 giây) rồi mới burst 20 bundle giữa stream — GET phát sinh trong cửa sổ 12 giây = **0** (ảnh: 20 dòng chèn đầu bảng đủ `In 48,2k | Out 1,2k | Cache 36,2k | 75%`, đường đi `A-1 -> B-1`, tổng 25). Burst 5 sau reconnect trong cửa sổ sạch kế tiếp cũng = **0**.
- Trước cửa sổ sạch có đúng 3 GET tải đầu: `requests` trang 1 (tải đầu), `requests` `page_size=1000` (`discover_clients` có sẵn từ trước, ngoài cửa sổ), `facets` đi kèm tải đầu. Sự kiện cũ không bundle không xuất hiện vì stub ở hold không phát `body_second`.
- Pha reconnect: đóng stream -> 1 cặp (requests+facets) ngay khi rớt (poll dự phòng 10 giây, đúng thiết kế) rồi stream mới mở -> đúng 1 cặp đối chiếu (log app `sse reconnected after loss — one-shot reconcile`), sau đó idle không thêm (tổng 4 GET trong cửa sổ reconnect 12 giây). Đây là đối chiếu một lần ĐÚNG thiết kế, nằm ngoài cửa sổ burst sạch.
- Kết luận: không có GET do app gây trong cửa sổ burst sạch; không sửa hành vi app. Thêm test hồi quy `sseinsb_clean_burst_after_load_inserts_without_followup_load` chốt burst sạch không đặt dirty/auto_pending. `cargo test --release` **112/112 PASS** (111 + 1 mới; log `results/sseins-b-test.log`, đĩa trống ~9,0G trước cargo, tuần tự `CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=2`). Không commit/push/bump/tag/release (version 0.1.25 giữ nguyên); không gọi `/api/clients`; không đối chiếu định kỳ; chưa kiểm chứng Windows/daemon thật v0.8.25.

### Phát hành v0.1.26 (2026-12-16)

Render burst được chủ máy duyệt 2026-12-16 00:09 +07. Bump một
lần 0.1.25→0.1.26, CHANGELOG chốt v0.1.26, SPEC version cập
nhật. Test local 112/112, windows-gnu 0 lỗi. Push base
b2c8595111d14140505c24b158795820d8c0df88, commit/tag
8bea912e687ed5f6f3481b1af3d29d1b134e86e0. CI run 49600645034
completed/success. Asset nh-logs-v0.1.26-windows-x64.exe
4.267.008 bytes, sha256
97c541102c0563addb8cc6b708beffe84667bbe9b37f3ba880bce7b5742fbb71.
Release: https://github.com/ngohuunam/nh-logs/releases/tag/v0.1.26
Chưa kiểm chứng: Windows thật + daemon thật v0.8.25; nút Cập
nhật lỗi đỏ lần trước chưa rõ nguyên nhân.

## 44. Hiệu năng render F1 + tooltip lazy F2(a) (perffix-a, chưa phát hành)

- F1: `render_table` và `render_turns` chỉ format/layout/interact các
  hàng giao clip rect của ScrollArea cộng đệm 2 hàng mỗi phía; hàng
  ngoài khoảng vẽ được thay bằng spacer cùng chiều cao nên chiều cao
  cuộn tổng không đổi. Hàm thuần `visible_rows_before` (test biên
  riêng, 9 test). Bảng Lượt dùng chiều cao hàng mở rộng đo ở frame
  trước để tính khoảng đúng trước khi vẽ. Reveal hàng chọn bằng phím
  ↑/↓ giữ nguyên (hàng chọn luôn nằm trong khoảng vẽ ở frame reveal).
  Mini mode giữ nguyên (tối đa 3 hàng).
- F2(a): tooltip của ô chỉ dựng chuỗi khi con trỏ thật sự nằm trên ô
  (closure dựng khi cần), cắt các bản sao chuỗi vô điều kiện mỗi
  hàng/frame ở cả hai bảng. Nội dung tooltip không đổi.
- Kiểm chứng: `cargo test --release` 121/121 PASS (112 cũ + 9 test
  biên mới); smoke Xvfb với stub page_size=100 — log app ghi khoảng
  hàng được định dạng mỗi frame (đầu trang 26–28/100, cuộn giữa
  28–29/100 thay vì 100/100), ảnh trong results/ (perffix-a-shot*.png).
  Số hàng được định dạng giảm từ toàn trang xuống còn số hàng nhìn
  thấy cộng đệm; trước khi sửa mọi hàng đều được định dạng mỗi frame
  (theo mã nguồn cũ). Không commit/push/bump/tag/release; không đổi
  giao diện/hành vi nhìn thấy; chưa kiểm chứng Windows/daemon thật.

## 45. Sửa kế accounting chiều cao cuộn sau verdict perffix-a (perffix-b, chưa phát hành)

- ISSUE 1 (Requests phình chiều cao cuộn): `render_table` trước đây
  cấp phát khối `total_h` đầy đủ rồi cộng thêm spacer trên/dưới, khiến
  tổng chiều cao cuộn dài thêm phần hàng bị bỏ và cuối bảng thừa vùng
  trống. Nay mỗi hàng được vẽ cấp phát đúng một nhịp (26px), spacer
  đầu/cuối bù phần hàng bị bỏ; `total_h` chỉ còn là rect của painter
  (`table_scroll_height`). Ba phần spacer + hàng vẽ + spacer khớp đúng
  một lần tổng chiều cao (`windowed_scroll_parts`, có debug-assert).
- ISSUE 2 (Lượt mở rộng bị ghi đè): `pending_expanded_height` trước đây
  bị mọi hàng vẽ ghi đè, hàng thường kế tiếp kéo chiều cao về 26px làm
  frame sau thiếu chiều cao mở rộng và có thể cắt hàng thật ngay sau.
  Nay chỉ chính hàng mở rộng mới ghi chiều cao đo được, qua hàm thuần
  `next_expanded_height` (không có đo lường thì giữ nguyên).
- Kiểm chứng: `cargo test --release` 125/125 PASS (121 cũ + 4 test
  thuần mới về `table_scroll_height`/`windowed_scroll_parts`/
  `next_expanded_height`, gồm cả trường hợp hàng ngay sau hàng mở
  rộng). Smoke Xvfb (stub 100 hàng/trang, tự xem ảnh trước khi đặt
  tên): Requests cuộn giữa thật (header đã cuộn khỏi khung, timestamp
  giữa trang, bảng đầy viewport, không trống giữa hàng —
  perffix-b-shot1-requests-mid.png); cuộn tới cuối log giữ draw ở cuối
  trang (draw …..100) — perffix-b-shot1b-requests-end.png (vùng trống
  dưới hàng cuối trong ảnh là phần viewport chưa đầy do tổng nội dung
  đúng một lần, không phải vùng cuộn thừa: bằng chứng ở log draw chạm
  100 và ảnh giữa đầy viewport); bảng Lượt thật
  (perffix-b-shot2-turns.png) và mở rộng một hàng Lượt kèm hàng kế
  tiếp vẫn hiển thị ngay dưới vùng mở rộng
  (perffix-b-shot3-turns-expanded.png, hàng mở rộng là lượt thứ hai
  trong ảnh); mini mode thật 3 hàng không header
  (perffix-b-shot4-mini.png, cửa sổ mini 1400x80 theo geometry + log
  "mini mode ON/restored", ảnh crop đúng cửa sổ). Phím tắt 1/2/F9
  không tới app trong Xvfb không WM như lượt trước đã ghi nhận nên
  Lượt/mini được vào bằng config + click chuột, không suy đoán.
  Không commit/push/bump/tag/release; không đổi giao diện/hành vi
  nhìn thấy ngoài 2 sửa trên; không làm F3–F9; chưa kiểm chứng
  Windows/daemon thật.

## 46. Bằng chứng cuộn-cuối + một file rows duy nhất sau verdict perffix-b (perffix-c, chưa phát hành)

- ISSUE 1 (rows log bị ghi đè): lượt perffix-b dùng 3 script smoke,
  mỗi script ghi đè `perffix-b-rows-per-frame.txt` nên file cuối chỉ
  còn 2 dòng mini trong khi result khai draw tới …100 và turns 3/3.
  Lượt này MỘT lượt chạy duy nhất (`results/perffix-c-smoke.py`, sửa
  tối thiểu từ smoke5/6/7 của b): mọi pha append nối tiếp vào MỘT
  file cuối `results/perffix-c-rows-per-frame.txt` có nhãn pha
  (Requests đầu trang → cuộn giữa → cuộn tối đa; Lượt; Lượt mở rộng;
  mini), không lượt sau ghi đè lượt trước. Mọi khoảng draw khai trong
  result đều có nguyên văn trong file cuối này.
- ISSUE 2 (ảnh cuộn-cuối chưa đối chiếu): trước sửa, ở cuộn TỐI ĐA
  THẬT (draw ổn định không đổi qua ≥3 lần đọc + thêm 10 nấc vẫn không
  đổi) ảnh vẫn trống ~5–6 nhịp (130–150px) dưới hàng cuối trong khi
  draw đã chạm hàng cuối — đó là bug thật, không phải viewport chưa
  đầy. Nguyên nhân: kế toán spacer + hàng vẽ theo pitch của perffix-b
  đã đúng một lần, nhưng closure cuộn của bảng Requests không ép
  `item_spacing.y` về 0 như bảng Lượt trong khi spacing y toàn cục
  của app là 6px; egui cộng 6px phantom sau MỖI allocate, cursor đi
  nhanh hơn tọa độ sơn thật (hàng được sơn bằng painter tại
  `header_h + lead + i*pitch` tính tay) nên tổng nội dung phình thêm
  (cửa sổ cuối 78..100: 24 allocate × 6px = +144px) và egui cho cuộn
  quá cuối thật đúng bằng vùng trống đó. Sửa tối thiểu: ép
  `item_spacing.y = 0` đầu closure `render_table`. Hàm thuần
  `scroll_cursor_end` + test `cursor_end_equals_scroll_height_at_zero_spacing`
  chốt điểm cuối cursor khớp `table_scroll_height` ở mọi cửa sổ vẽ
  khi spacing_y = 0 và lượng phantom khi spacing_y = 6.
- Kiểm chứng: `cargo test --release` 126/126 PASS (125 của
  perffix-b + 1 test thuần mới), chạy tuần tự CARGO_INCREMENTAL=0
  CARGO_BUILD_JOBS=2, đĩa trống ~4,6G. Smoke Xvfb sau sửa (stub 100
  hàng/trang, page_size=100, since=Tất cả; tự xem ảnh trước khi
  khai): cuộn tối đa thật kết thúc ở draw 72..100 (trước sửa:
  78..100) và ảnh `perffix-c-shot1-requests-end.png` — hàng cuối
  15-12 23:17:47 (hàng 100/100) sát đáy viewport, trống dưới chỉ
  ~0,6–0,8 nhịp; bảng Lượt mở rộng kèm hàng kế tiếp vẫn hiển thị
  (`perffix-c-shot3-turns-expanded.png`); mini đúng 3 hàng, không
  header/filter/footer, geometry 1400x80 + log "mini mode ON".
  Tài liệu lỗi trước sửa giữ ở `perffix-c-rows-prefix.txt` /
  `perffix-c-smoke-prefix.out` (không dùng làm bằng chứng cuối).
  Không commit/push/bump/tag/release; không làm F3–F9; không đổi
  giao diện/hành vi nhìn thấy ngoài sửa vùng trống cuộn-cuối; chưa
  kiểm chứng Windows/daemon thật.


## 47. Dựng row một lần + gate trước clone, đường SSE insert (perffix-d, chưa phát hành)

- Đường tab đang mở trước đây dựng hai lần mỗi sự kiện đủ điều kiện
  chèn: `insertable_live` dựng `to_row()`/`to_turn_row()` chỉ để kiểm
  tra (bản đầu bị huỷ), rồi `try_insert_live` dựng lại. Nay kiểm-tra-
  rồi-chèn gộp một chỗ (`build_insert_row_live`): gate rẻ → trùng →
  predicate phẳng → dựng row đúng 1 lần → bản đầy đủ trên row; row
  được mang thẳng sang bước chèn qua `LiveAction::Insert(BuiltRow)` +
  `insert_built_row_live`. Đường Turns cùng mẫu.
- Gate rẻ chạy TRƯỚC khi dựng row ở cả ba đường (tab đang mở qua
  `build_insert_row_live`, tab nền và lần chèn trực tiếp qua
  `try_insert_live`/`try_insert_live_turn`): page/mode gate sẵn có,
  trùng `request_id` (so chuỗi tham chiếu) / trùng `(session, turn)`
  trên chuỗi phẳng, và predicate filter-khớp không-cần-row
  (`flat_filter_for_insert` / `flat_turn_filter_for_insert`: outcome/
  client/leg/request_type/error_class/cache/tag/triage chứa). Các
  predicate này chỉ nhanh-chặn — false ở đây chắc chắn false ở bản
  đầy đủ (`matches_filter_for_insert` / `matches_turn_filter_for_insert`
  trên row dựng vẫn là quyết định cuối khi thật sự chèn); tab nền đã
  qua gate loaded/page mà trùng/không khớp không còn dựng row thừa.
- `normalize_with_bundle` bỏ deep-clone nguyên 3 struct bundle:
  `mem::take` tạm từng struct ra, patch bằng tham chiếu rồi đặt lại;
  bundle còn nguyên cho `to_row()`/`to_turn_row()` dùng sau. Ở
  `to_row()`/`to_turn_row()`, `tags`/`limit_usage` chỉ clone khi thật
  sự cần (rỗng thì dùng `Vec::new()` thay vì clone vec rỗng) — kết
  quả row không đổi. Clone vô điều kiện còn lại (các chuỗi phẳng
  điền vào row/item mới) là bắt buộc vì row sở hữu dữ liệu của nó.
- `effective_outcome()`/`effective_client_id()` (và `effective_leg_id`
  cùng mẫu) trả `Cow<str>` mượn tham chiếu các chuỗi sẵn có thay vì
  `String` mới mỗi lần gọi; mọi điểm gọi đã sửa, giá trị giữ nguyên.
- Kiểm chứng: `cargo test --release` 130/130 PASS (126 của perffix-c
  + 4 test thuần mới: `f3_live_insert_builds_row_once_and_gates_before_build`,
  `f3_flat_gates_match_full_row_verdicts_on_swept_vectors` (17 bộ
  lọc × 10 vector payload: gate phẳng và bản đầy đủ cho cùng kết
  luận chặn/qua), `f3_effective_accessors_keep_values_and_borrow_existing_strings`,
  `f3_normalize_keeps_bundle_intact_for_to_row`), chạy tuần tự
  CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=2, đĩa trống ~4,6G. Ngoài phạm
  vi đợt này (ghi để đợt sau nếu còn ngân sách): clone `final_error`
  cho toast (mục 5 audit, ~1% traffic). Không commit/push/bump/tag/
  release; không lấn F4–F9; không đổi giao diện/hành vi nhìn thấy
  (tập điều kiện chèn, khớp filter, giá trị `effective_*` giữ nguyên);
  chưa kiểm chứng Windows/daemon thật. Smoke Xvfb chạy lại bằng
  script của perffix-c (`perffix-c-smoke.py`, đầu ra
  `results/perffix-d-smoke.out`): draws khớp lượt trước (đầu trang
  0..25→0..27, giữa 51..81→51..82→52..82, cuối tối đa thật
  71..100→72..100 kèm `MAX-CONFIRM ... stable_reads=3
  confirm10_same=True`, turns 0..3, mini ON + geometry 1400x80) —
  không hồi quy hiển thị (ảnh `perffix-c-shot1-requests-end.png`
  được script chụp lại ở lượt này và đã tự xem: hàng cuối sát đáy
  viewport, vùng trống dưới chỉ ~0,3–0,5 nhịp).

## 48. Cache facets theo chữ ký + TTL theo tải (perffix-e, chưa phát hành)

- Trước đây `spawn_tab_load` gửi GET `/api/logs/facets` nối tiếp sau
  GET logs ở MỌI lần tải Requests (kể cả Auto/Background khi gần như
  không có gì đổi), tốn một GET + daemon tính facet mỗi lần tải tự
  động. Nay facets được cache theo chữ ký của `facets_variant()`:
  chỉ fetch khi tải tay (Manual), chữ ký đổi, chưa có facets, hoặc
  quá TTL ngắn `FACETS_TTL` = 20 giây; tải Auto/Background cùng chữ
  ký trong TTL giữ nguyên facets đang hiển thị và bỏ GET. Lần tải
  Requests đầu tiên (chưa có facets) luôn fetch.
- Chữ ký (`LogQuery::facets_signature`, api.rs): đúng tập param
  `facets()` gửi đi = `params(false)` của `facets_variant()` —
  giữ `q`, `leg_id`, `cache_status`, `request_type`, `tag`,
  `error_class`, `warning_code`, `trace_id`; bỏ `client_id`,
  `outcome` và toàn bộ cờ triage (như `facets_variant()` sẵn có);
  không gồm phân trang (`page`/`page_size`) vì `facets()` dùng
  `params(false)`. `since_ts` được thay bằng `since_preset`
  ("1h"/"24h"/...) làm khóa khoảng: `since_ts` là mốc tuyệt đối
  trôi theo từng giây (`now - preset`) nên hai lần tải cùng preset
  không bao giờ trùng chữ ký.
- Semantics lỗi giữ nguyên: lỗi facets giữ facets cũ, không chặn
  bảng chính và KHÔNG cập nhật mốc lấy thành công (lần đủ điều
  kiện sau thử lại). Facets trả về cho chữ ký cũ/không còn khớp
  trạng thái hiện tại không ghi đè số đếm của chữ ký mới: ngoài
  generation guard sẵn có ở handler, `Msg::Facets` mang chữ ký
  lúc gửi và chỉ ghi khi đúng chữ ký đang chờ và còn khớp bộ lọc
  hiện hành (`record_facets_ok`); lỗi chỉ bỏ chữ ký chờ
  (`record_facets_err`). Health gate và đường Turns không đụng.
- Kiểm chứng: `cargo test --release` 133/133 PASS (130 của
  perffix-d + 3 test thuần mới:
  `facets_signature_ignores_excluded_fields_paging_and_since_drift`,
  `f4_facets_fetch_decision_signature_manual_ttl_missing`,
  `f4_facets_record_only_on_matching_success_and_keep_on_error`),
  chạy tuần tự CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=2, đĩa trống
  ~4,6G. Không commit/push/bump/tag/release; không lấn F5–F9;
  không đổi giao diện ngoài số đếm chip có thể cũ tối đa 20 giây
  (đánh đổi đã nêu ở audit); chưa smoke runtime/daemon thật ở
  đợt này (render không bắt buộc).

## 49. Nhịp repaint nền theo mốc kế tiếp + đường tắt khi ẩn (perffix-f, chưa phát hành)

- Trước đây cửa sổ ẩn hẹn frame 400ms vô điều kiện và mỗi frame đó
  vẫn chạy trọn `update()` (kể cả `render_toast_window` trên viewport
  rỗng) — 2,5 fps nền ngay cả khi rảnh. LIVE bật mà rảnh hẹn 5s/frame
  chỉ để lật mốc Lost>15s + tươi tooltip; toast sống hẹn cứng 500ms.
  Trace mọi chỗ hẹn trong `update()` (app.rs): (1) ẩn 400ms —
  BỎ, thay bằng đường tắt dưới đây; (2) toast 500ms — BỎ, thay bằng
  mốc hết hạn sớm nhất; (3) khối nhịp nền: đang tải 500ms + LIVE
  rảnh 5s + hàng đợi 100ms + `auto_retry_delay` theo mốc cổng 2s —
  trần 500ms chỉ khi chưa có mốc nào mà còn tải/hàng đợi (mốc có thì luôn thắng trần — sửa wording ở đợt perffix-g, §50), giữ
  nguyên mốc cổng auto, bỏ nhịp 5s thay bằng mốc Lost chính xác
  (byte cuối + `SILENCE_LIMIT` 15s, chỉ khi LIVE Connected chưa
  Lost) và thêm mốc poll dự phòng kế tiếp (chỉ khi
  `sse::should_fallback_poll` đủ điều kiện). Các đường còn lại giữ
  nguyên, không đụng: mọi thread nền (tải bảng/facets/detail/tags/
  export, health, dịch, kiểm tra/tải bản mới, SSE) đều tự
  `request_repaint()` qua `ctx_handle` khi có kết quả; thread pump
  tray + subclass Win32 (tray.rs) tự `request_repaint()` và tự hiện
  cửa sổ ở mức OS cho Show/OnlyErrors/double-click, Quit thoát tại
  chỗ — nhịp tray không dựa vào frame nền. Translation/update-check
  không có hẹn riêng (kết quả về qua `Msg` + repaint) nên không cần
  mốc; poll dự phòng DỰA vào frame nền nên mốc kế tiếp gồm cả nó.
- Hàm thuần `next_repaint_delay(WakeInputs)` (app.rs) lấy mốc nhỏ
  nhất trong {toast hết hạn, Lost, poll dự phòng, cổng auto}; sàn
  16ms chống vòng lặp bận khi mốc đã tới. Không mốc + không việc
  nền → không hẹn (`None`). TTL toast 10s gom về hằng `TOAST_TTL`
  dùng chung cho hết hạn và mốc hẹn.
- Đường tắt khi ẩn: khi `window_hidden` và không có toast, sau khi
  đã chạy hết phần xử lý cần thiết trong frame (sync state, rút tray
  action + poll trực tiếp, pump `Msg`, cổng tải tự động, poll dự
  phòng, hẹn mốc kế tiếp) thì chỉ cập nhật tooltip tray rồi return —
  không gọi `render_toast_window` (viewport rỗng) và không vẽ cửa sổ
  chính. Khi cửa sổ hiện, `render_toast_window` vẫn được gọi mỗi
  frame như cũ (viewport thường trực tránh cửa sổ to giữa màn hình
  trên Windows — ghi chú v0.1.18 giữ nguyên); ẩn mà có toast cũng đi
  qua nó để toast vẫn hiện/hết hạn đúng mốc.
- Kiểm chứng: `cargo test --release` 136/136 PASS (133 của
  perffix-e + 3 test thuần mới `f5_wake_tests`: không mốc không
  hẹn, mốc toast/Lost/poll, mốc sớm nhất thắng + trần việc nền +
  sàn), chạy tuần tự CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=2.
  Không commit/push/bump/tag/release; không lấn F6–F9 (phần hẹn
  toast thuộc F5 đã làm ở đây; viewport thường trực ở đường hiện
  giữ nguyên); không đổi giao diện/hành vi nhìn thấy. NOT_VERIFIED:
  runtime/daemon thật và Windows (không smoke ở đợt này).

## 50. Gộp lưu cấu hình + wording F5 (perffix-g, chưa phát hành)

- Wording F5 (sửa theo verdict perffix-f): `next_repaint_delay` cho
  mốc luôn thắng trần `BACKGROUND_WAIT_CEILING` 500ms kể cả khi mốc
  xa hơn 500ms; trần chỉ áp khi chưa có mốc nào mà còn việc nền.
  Sửa SPEC §4 + §49 dưới đây cho khớp code, bỏ khẳng định nhịp
  "Đang tải lại…" không đổi (trần này không giữ nhịp cố định đó).
  Hành vi code F5 không đổi ở đợt này.
- F7 — gộp lưu cấu hình qua một cổng 500ms: token GitHub và cấu hình
  dịch trong Cấu hình không còn `config::save` ngay mỗi ký tự; ô
  nhập đổi chỉ đánh dấu `state_dirty` (cổng trong
  `sync_persisted_state` và đường thoát ghi đĩa). Snapshot
  `to_cfg` mọi tab chỉ chạy khi `state_dirty` hoặc cổng 500ms tới hạn
  (`snapshot_tab_state` + mốc `last_state_snapshot`), frame rảnh
  không dựng `Vec<TabCfg>` mỗi frame. `config::save` ghi nguyên tử
  qua `config.json.tmp` + rename. `on_exit` và nút Thoát trong Cấu
  hình (`quit_app`) gọi `flush_persisted_state` ghi nốt phần chưa tới
  cổng; Quit từ tray đi thẳng `process::exit` ở pump nên vẫn trông
  vào bản ghi gộp 500ms như trước.
- F6 — `discover_clients` chỉ chạy khi `known_clients` trống và lấy
  trang 200 thay 1000 (đã nhớ client thì không tải lại trang chỉ để
  khôi phục cùng danh sách).
- F8 — line-reader SSE dùng `std::mem::take` thay `clone` mỗi dòng.
- F9 — đã phủ bởi F5: hẹn repaint theo mốc hết hạn sớm nhất của
  toast đang sống (`TOAST_TTL` dùng chung để retain hết hạn trong
  `render_toast_window`), không còn nhịp 500ms cứng riêng cho toast;
  không sửa trùng ở đợt này.
- Kiểm chứng: `cargo test --release` (xem result perffix-g); render
  Xvfb bảng chính + Cấu hình dưới stub (ảnh vào results/). Không
  commit/push/bump/tag/release; không đổi giao diện/hành vi nhìn
  thấy ngoài các mục trên. NOT_VERIFIED: runtime Windows (đường
  rename/Thoát thật), daemon thật.

## 51. Vệ sinh cây + wording Quit-tray (perffix-h, chưa phát hành)

- Xoá `results-tmp-checkpoint.md` sót trong cây nguồn (verdict
  perffix-g); cây nay gồm đúng 37 file nguồn như tar gốc, không còn
  file rác ngoài phạm vi nguồn.
- Sửa câu CHANGELOG mục F7/perffix-g cho khớp code: `on_exit` và nút
  Thoát trong Cấu hình (`quit_app`) flush ghi nốt phần chưa tới cổng
  500ms; riêng Quit từ tray ở pump đi thẳng `process::exit` nên chỉ
  trông vào bản ghi gộp 500ms, phần <500ms cuối có thể chưa ghi.
  Không đổi code/hành vi; rename nguyên tử trên Windows vẫn
  NOT_VERIFIED như §50.

### Phát hành v0.1.27 (2026-12-16)

Chuỗi tối ưu F1–F9 verdict PASS (perffix-a..h), owner duyệt
render + lệnh cắt 2026-12-16 09:50 +07. Bump một lần
0.1.26→0.1.27, CHANGELOG chốt v0.1.27, SPEC version cập nhật.
Test local 136/136, windows-gnu 0 lỗi. Push base
8bea912e687ed5f6f3481b1af3d29d1b134e86e0, commit/tag
9a7854a7fe9e0d8675a4b62df9c9429152128c16. CI completed/success.
Asset nh-logs-v0.1.27-windows-x64.exe 4.288.512 bytes, sha256
93ed539efb9a4ee7448f1decdcdb3ca15721f68f301f366d0da1698c9872d1af.
Release: https://github.com/ngohuunam/nh-logs/releases/tag/v0.1.27
Mở: panel cố định vị trí gọi 2 API/record khi trôi — thiết kế
kênh SSE detail riêng đã trình, chờ owner duyệt triển khai.
Chưa kiểm chứng: Windows thật + daemon thật.

## 52. Mặc định 25 hàng/trang (page25-a, chưa phát hành)

- Lệnh owner 2026-12-16 10:59 +07: mặc định 25 hàng/trang.
  `default_page_size()` 50→25 trong `src/config.rs`.
- Kiểm tra UI: ĐÃ có UI chọn page_size (thanh phân trang
  `render_pagination` và ô "Số dòng/trang" trong Cấu hình, đều
  25/50/100), nên không đổi thẳng mọi 50: thêm cờ serde
  `page_size_chosen` (default false = chưa từng chọn tay). Migration
  một lần `migrate_page_size_to_25` trong `load()`: chỉ khi cờ false
  VÀ `page_size==50` (giá trị mặc định cũ đã ghi ra đĩa) mới chuyển
  25, đặt cờ true và lưu lại config. Giá trị khác 50 giữ nguyên; 50
  đã chọn tay (cờ true) giữ nguyên. Hai điểm UI đổi page_size đặt
  cờ true (ngay cả chọn lại đúng 50).
- Test: thêm 5 test config (mặc định 25; thiếu trường → 25; 50 chưa
  chọn → migrate đúng một lần sang 25; 25/100 giữ nguyên; 50 đã chọn
  giữ nguyên). `cargo test --release` 141/141 PASS (136 cũ + 5 mới).
- Render Xvfb + stub `STUB_ITEMS=120`, config cũ `page_size=50`
  (không cờ) đặt `changelog_seen_version` để không mở modal:
  ảnh `results/page25-a-render-25rows.png` tự xem — bảng hiện đúng
  25 hàng, selector "25 dòng/trang", "Trang 1 / 5" (tổng 120);
  config trên đĩa sau khi chạy: `page_size=25`,
  `page_size_chosen=true`. Lần render đầu modal Changelog che bảng
  và preset 1h chỉ còn 5 hàng nên chụp lại như trên.
- Không commit/push/bump/tag/release. NOT_VERIFIED: Windows thật.

### Phát hành v0.1.28 (2026-12-16)

Mặc định 25 hàng/trang + migration một lần (page25-a verdict
PASS), owner duyệt render + lệnh cắt 2026-12-16 12:06 +07.
Bump một lần 0.1.27→0.1.28, CHANGELOG chốt v0.1.28, SPEC
version cập nhật. Test local 141/141, windows-gnu 0 lỗi.
Push base 9a7854a7fe9e0d8675a4b62df9c9429152128c16, commit/tag
7e52e29102605a669bc0a51494f363cd4741d511. CI completed/success.
Asset nh-logs-v0.1.28-windows-x64.exe 4.289.024 bytes, sha256
5bb7518ab51f5d6386e6190f7dea0eb3f24242fe5e30d9bed4a218f881a94ecf.
Release: https://github.com/ngohuunam/nh-logs/releases/tag/v0.1.28

### Sửa phân trang không tải (pagefix-a, chưa phát hành)

- Nguyên nhân gốc: `start_tab_load` (src/app.rs) áp
  `MAX_CONCURRENT_LOADS = 2` cho cả `LoadKind::Manual`. Khi hai lần tải
  Auto/Background còn đang chạy, bấm Trang sau/trước hoặc đổi
  25/50/100 dòng/trang chỉ được đẩy vào `queued_loads`; UI đổi nhãn
  trang/cỡ trang và hiện "Đang tải lại..." nhưng không gửi GET cho
  truy vấn tay mới. Tái hiện bằng stub Xvfb: (a) LIVE + 2 tab + stub trễ
  4s — sau reset, bấm Trang sau không có GET nào trong 1s, ảnh
  `results/evidence/pagefix-a-before-next-saturated.png` cho thấy "Trang
  2 / 5" + "Đang tải lại..." nhưng bảng vẫn dữ liệu trang 1; (b) bấm
  Tải lại 2 lần (đủ trần) rồi chọn 100 — ảnh
  `results/evidence/pagefix-a-before-pagesize100-queued.png` cho thấy
  "100 dòng/trang" và "Đang tải lại..." mà không có GET
  `page_size=100`; stats lưu cạnh ảnh trong `results/evidence/`.
- Sửa tối thiểu: thêm `load_gate(LoadKind, in_flight)` — chỉ
  Auto/Background bị xếp hàng khi chạm trần; Manual luôn `StartNow`,
  đồng thời `start_tab_load` xóa mọi yêu cầu cũ cùng tab khỏi
  `queued_loads` khi bắt đầu tải tay để lần mới nhất thắng. Thêm test
  hồi quy `manual_load_never_waits_in_queue_at_concurrency_cap`.
- Kiểm chứng sau sửa: `cargo test --release` 142/142 PASS (141 cũ + 1
  mới). Do đĩa đầy (ENOSPC khi build test vào target shared), lần chạy
  test/build dùng `CARGO_TARGET_DIR=/dev/shm/nh-logs-target`; không xóa
  target shared. Kịch bản bão 2 tải chạy dở: chọn 25 phát ngay GET
  `page=1&page_size=25` (stats 2 GET `page_size=100` → thêm GET 25);
  bấm Trang sau phát ngay GET `page=2&page_size=25`. Render Xvfb
  `STUB_ITEMS=120`, ảnh `results/pagefix-a-render-page2.png` ("Trang 2 /
  5", 25 dòng/trang, bảng trang 2) và
  `results/pagefix-a-render-100rows.png` ("Trang 1/2", "100
  dòng/trang", bảng có dữ liệu) đã tự xem.
- Không commit/push/bump/tag/release. NOT_VERIFIED: Windows thật.

### Phát hành v0.1.29 (2026-12-18)

Sửa phân trang không tải (pagefix-a/b verdict PASS; gốc trần
MAX_CONCURRENT_LOADS=2 áp cả Manual), owner duyệt render +
lệnh cắt 2026-12-18 13:24 +07. Bump một lần 0.1.28→0.1.29,
CHANGELOG chốt v0.1.29, SPEC version cập nhật. Test local
142/142, windows-gnu 0 lỗi. Push base
7e52e29102605a669bc0a51494f363cd4741d511, commit/tag
375b74d1b5cde040078927e44c61a459018f10f1. CI completed/success.
Asset nh-logs-v0.1.29-windows-x64.exe 4.289.024 bytes, sha256
126816dccf1c2e53f757ca6f930c7f3feae1bb2b914ceee6d755d273826eefe2.
Release: https://github.com/ngohuunam/nh-logs/releases/tag/v0.1.29

## 53. Dropdown Client tự cập nhật (clientref-a + clientref-b, chưa phát hành)

- Bối cảnh: owner báo 2026-12-19 08:19 +07 có client mới mà dropdown
  Client không có. Gốc: `discover_clients` (F6 perffix-g) chỉ chạy khi
  `known_clients` trống; `note_clients` chỉ nạp từ trang log đã tải;
  `handle_sse` không ghi client từ payload SSE.
- Sửa: (1) mọi `request_logged` gọi `note_clients(item.client_id,
  item.client_label)` ngay sau `normalize_with_bundle`, trước mọi xét
  tab/lọc — client mới vào dropdown tức thì, 0 API thêm; (2) mở
  dropdown Client (`render_client_filter` khi popup vừa mở) gọi
  `discover_clients_on_open` — bắn một trang Requests không lọc client
  (`client_discover_query`: page 1, page_size 200, mặc định không lọc)
  ở thread nền, gộp qua `Msg::Clients` → `note_clients`; throttle
  `CLIENT_DISCOVER_THROTTLE = 60s` (`take_client_discover_slot`), không
  chặn UI; không áp điều kiện `known_clients` trống. Đường khởi động
  `discover_clients` giữ nguyên F6 (chỉ chạy khi
  `startup_discover_needed` tức `known_clients` trống). Không gọi
  `/api/clients`.
- Test: thêm 3 test trong `client_refresh_tests` — SSE client mới vào
  `known_clients` khi tab lọc chỉ client cũ + gộp không nhân đôi/cập
  nhật nhãn đúng; throttle 60s (0/30/59/60/61s) và đường dropdown vẫn
  chạy khi `known_clients` không trống; query discover không lọc page
  200 + F6 chỉ khi trống. `cargo test --release` 145/145 PASS (142 cũ
  + 3 mới).
- Render Xvfb 1600×1000 + bản stub cục bộ trong scratch (SSE
  `request_logged` phát `client_id=mcp-new-sse`,
  `client_label=Client Mới SSE`; trang requests không chứa client này;
  config `known_clients` chỉ có `claude-code`) — app LIVE nhận SSE rồi
  mở dropdown Client hiện cả `Claude Code` và `Client Mới SSE`; ảnh
  `results/clientref-a-render-dropdown-sse.png` đã tự xem. Config lưu
  xuống đĩa có `mcp-new-sse` xác nhận SSE ghi ngay.
- Bổ sung clientref-b (owner 2026-12-19 08:29 +07): thêm nút icon
  refresh `↻` (Inter có U+21BB, thiếu `⟳`) ngay cạnh dropdown Client
  trong Bộ lọc nâng cao, tooltip “Cập nhật danh sách client”. Bấm:
  `refresh_clients_manual` → `prepare_client_discover(now, force=true)`
  bỏ throttle 60 giây và ghi mốc mới, dùng lại `spawn_client_discover`
  (page 1, `page_size=200`, không lọc, không gọi `/api/clients`); nút
  disable + đổi nhãn `…` tới khi `Msg::Clients` về; lỗi discover (kể cả
  lỗi tạo API client) gửi về qua `Msg::Clients(Err)` và hiện ngắn gọn
  dưới bộ lọc nâng cao. Thêm test
  `manual_refresh_bypasses_throttle_and_loading_state_toggles` khóa bấm
  tay bỏ throttle, chặn khi đang tải, loading bật/tắt, `Ok` gộp client,
  `Err` giữ lỗi. `cargo test --release` 146/146 PASS; render Xvfb + stub
  thấy nút refresh cạnh dropdown và dropdown mở có client — ảnh
  `results/clientref-b-render-refresh.png` đã tự xem.
- Không commit/push/bump/tag/release. NOT_VERIFIED: Windows thật,
  daemon thật.
