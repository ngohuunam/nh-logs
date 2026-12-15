//! nh-logs — app Rust native xem Logs NH Router (M1 spike).
//! Chế độ thường: mở GUI egui. Chế độ `--self-test [base_url]`: chạy headless,
//! gọi /health + /api/logs/requests rồi in kết quả, không mở GUI.
//!
//! Trên Windows bản release dùng GUI subsystem — KHÔNG mở cửa sổ console
//! (cmd) đi kèm app (bản v0.1.1 bị lỗi này). Hệ quả: `--self-test` trên
//! Windows không có stdout — self-test là công cụ dev, chạy trên Linux/macOS.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod api;
mod app;
mod log;
mod badge;
mod changelog;
mod config;
mod fonts;
mod format;
mod icon;
mod models;
mod sse;
mod update;
mod toast;
mod translate;
mod tray;
mod wire;

use api::{ApiClient, LogQuery};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--self-test") {
        std::process::exit(run_self_test(&args));
    }
    let cfg = config::load();
    crate::log::line(&format!(
        "start nh-logs v{} base_url={}",
        env!("CARGO_PKG_VERSION"),
        cfg.base_url
    ));
    // Icon cửa sổ = logo nh-logs (src/icon.rs); giải mã fail thì chạy không icon.
    // start_in_tray: with_visible(false) KHÔNG đủ để hết chớp — eframe
    // 0.29.1 tự set_visible(true) vô điều kiện sau frame đầu (đọc source
    // epi_integration::post_rendering, v0.1.9). Watcher Win32 trong
    // tray.rs canh và SW_HIDE ngay khi cửa sổ lóe lên; app vẫn gửi
    // Visible(false) ở frame đầu như đường chính thức. Nếu tray dựng
    // hỏng, app tự hiện lại cửa sổ ở frame đầu (xem app.rs).
    // Hình học cửa sổ: khôi phục vị trí/kích thước đã nhớ trong config
    // (v0.1.9 — chủ phàn nàn mỗi lần mở phải sắp xếp lại).
    let (win_w, win_h) = match (cfg.win_w, cfg.win_h) {
        (Some(w), Some(h)) if w >= 800.0 && h >= 500.0 => (w, h),
        _ => (1440.0, 860.0),
    };
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title(crate::tray::window_title())
        .with_visible(!cfg.start_in_tray);
    if cfg.start_in_tray {
        // v0.1.11: sinh cửa sổ NGOÀI MÀN HÌNH ở cỡ 1×1. eframe ép hiện
        // cửa sổ sau frame đầu (post_rendering set_visible(true) vô điều
        // kiện) — hiện ở (-32000,-32000) cỡ 1×1 thì không ai thấy được,
        // hết phụ thuộc vào watcher 5ms chạy đua với nhịp quét màn hình
        // (v0.1.9 vẫn chớp trên máy thật). Lần mở thật đầu tiên từ tray,
        // app tự đưa cửa sổ về hình học đã nhớ (app.rs: offscreen_start).
        viewport = viewport
            .with_inner_size([1.0, 1.0])
            .with_position([-32000.0, -32000.0]);
    } else {
        viewport = viewport.with_inner_size([win_w, win_h]);
        if let (Some(x), Some(y)) = (cfg.win_x, cfg.win_y) {
            viewport = viewport.with_position([x, y]);
        }
    }
    if cfg.start_in_tray {
        crate::tray::spawn_startup_hide_watcher();
    }
    if let Some((rgba, width, height)) = icon::logo_rgba() {
        viewport = viewport.with_icon(eframe::egui::IconData {
            rgba,
            width,
            height,
        });
    }
    // Chỉ renderer glow (không wgpu). Framebuffer tối thiểu: không MSAA
    // (chữ egui là texture đã khử răng cưa sẵn nên không đổi chất lượng text),
    // không depth/stencil buffer (UI 2D không dùng), vsync bật.
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        multisampling: 0,
        depth_buffer: 0,
        stencil_buffer: 0,
        vsync: true,
        hardware_acceleration: eframe::HardwareAcceleration::Preferred,
        viewport,
        ..Default::default()
    };
    let initial_cfg = cfg.clone();
    if let Err(e) = eframe::run_native(
        "NH Logs",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_fonts(fonts::definitions());
            Ok(Box::new(app::NhLogsApp::new(initial_cfg.clone())))
        }),
    ) {
        eprintln!("Không mở được GUI: {e}");
        std::process::exit(1);
    }
}

/// Bộ đếm case cho self-test mở rộng (M2–M4): in PASS/FAIL từng case,
/// exit code != 0 nếu có bất kỳ case nào FAIL.
struct CaseBook {
    failures: u32,
}

impl CaseBook {
    fn case(&mut self, name: &str, ok: bool, detail: &str) {
        println!("CASE {name}: {} — {detail}", if ok { "PASS" } else { "FAIL" });
        if !ok {
            self.failures += 1;
        }
    }
}

/// Headless: verify đường API + parse + badge mà không cần màn hình.
/// base_url lấy theo thứ tự: tham số sau --self-test > env NH_LOGS_BASE_URL > config.
fn run_self_test(args: &[String]) -> i32 {
    let pos = args.iter().position(|a| a == "--self-test").unwrap();
    let base = args
        .get(pos + 1)
        .filter(|s| !s.starts_with("--"))
        .cloned()
        .or_else(|| std::env::var("NH_LOGS_BASE_URL").ok().filter(|s| !s.is_empty()))
        .unwrap_or_else(|| config::load().base_url);
    println!("nh-logs --self-test · base_url={base}");
    let mut book = CaseBook { failures: 0 };
    let client = match ApiClient::new(&base) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("SELF-TEST FAIL: {e}");
            return 1;
        }
    };
    match client.health() {
        Ok(h) => println!(
            "health: status={} version={} routing_version={} active_streams={}",
            h.status, h.version, h.routing_version, h.active_streams
        ),
        Err(e) => {
            eprintln!("SELF-TEST FAIL health: {e}");
            return 1;
        }
    }
    let query = LogQuery {
        page: 1,
        page_size: 5,
        ..Default::default()
    };
    let res = match client.log_requests(&query) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("SELF-TEST FAIL logs: {e}");
            return 1;
        }
    };
    println!("logs: total={} items_returned={}", res.total, res.items.len());
    println!(
        "summary keys: {}",
        res.summary.keys().cloned().collect::<Vec<_>>().join(", ")
    );
    if let Some(first) = res.items.first() {
        let b = badge::error_stage_badge(
            &first.outcome_category,
            first.status_code,
            first.final_error_class.as_deref(),
            &first.final_error_message,
        );
        println!(
            "first row: id={} outcome={} status={} badge={}",
            first.request_id,
            first.outcome_category,
            first.status_code,
            b.map(|x| x.label).unwrap_or_else(|| "(không có badge)".to_string())
        );
    }
    // in badge của mọi dòng để đối chiếu nhanh bằng mắt
    for (i, it) in res.items.iter().enumerate() {
        let b = badge::error_stage_badge(
            &it.outcome_category,
            it.status_code,
            it.final_error_class.as_deref(),
            &it.final_error_message,
        );
        println!(
            "row {}: {} outcome={} badge={}",
            i + 1,
            it.request_id,
            it.outcome_category,
            b.map(|x| x.label).unwrap_or_else(|| "(không có badge)".to_string())
        );
    }
    book.case("m1-list-badges", res.items.len() == 5, "5 fixture M1 còn nguyên");

    // ---- M2: chi tiết + diagnostics 2 dạng wire_shape ----
    match client.request_detail_raw("req-stub-final-error") {
        Ok((item, _raw)) => {
            let ok = !item.attempts.is_empty() && item.status_code == 502;
            book.case("m2-detail", ok, &format!("attempts={} status={}", item.attempts.len(), item.status_code));
        }
        Err(e) => book.case("m2-detail", false, &e),
    }
    match client.request_diagnostics("req-stub-final-error") {
        Ok(d) => {
            let w = wire::extract_wire(&d);
            let ok = w.as_ref().map(|v| v.stages.len() == 4 && !v.anomalies.is_empty()).unwrap_or(false);
            book.case(
                "m2-diagnostics-object",
                ok,
                &format!("trace_id={:?} stages={} anomalies={}", d.trace_id, w.as_ref().map(|v| v.stages.len()).unwrap_or(0), w.as_ref().map(|v| v.anomalies.len()).unwrap_or(0)),
            );
        }
        Err(e) => book.case("m2-diagnostics-object", false, &e),
    }
    match client.request_diagnostics("req-stub-recovered") {
        Ok(d) => {
            let w = wire::extract_wire(&d);
            let ok = w.as_ref().map(|v| v.stages.len() == 4).unwrap_or(false);
            book.case("m2-diagnostics-string", ok, "wire_shape dạng JSON string parse được");
        }
        Err(e) => book.case("m2-diagnostics-string", false, &e),
    }

    // ---- M3: turns + nạp đợt 10 ----
    match client.log_turns(&LogQuery { page: 1, page_size: 50, ..Default::default() }) {
        Ok(t) => {
            book.case("m3-turns-list", !t.items.is_empty(), &format!("turns={}", t.items.len()));
            if let Some(big) = t.items.iter().find(|x| x.request_count >= 25) {
                let mut counts = Vec::new();
                let mut total_cnt = 0i64;
                for offset in [0i64, 10, 20] {
                    match client.turn_requests(&big.session_id, &big.turn_id, offset, 10) {
                        Ok(r) => {
                            counts.push(r.items.len());
                            total_cnt = r.turn_totals.cnt.unwrap_or(0);
                        }
                        Err(e) => {
                            counts.clear();
                            book.case("m3-turn-batch", false, &e);
                            break;
                        }
                    }
                }
                if !counts.is_empty() {
                    let ok = counts == vec![10, 10, 5] && total_cnt == 25;
                    book.case("m3-turn-batch", ok, &format!("đợt={counts:?} turn_totals.cnt={total_cnt}"));
                }
            } else {
                book.case("m3-turn-batch", false, "không có lượt ≥25 request trong fixture");
            }
        }
        Err(e) => book.case("m3-turns-list", false, &e),
    }

    // ---- M3: tags round-trip (trên req-stub-ok để không đụng fixture khác) ----
    let tag_rt = (|| -> Result<String, String> {
        let before = client.tags_list()?;
        if !before.iter().any(|t| t == "can-xem") {
            return Err("tags list thiếu can-xem".into());
        }
        client.add_tag("req-stub-ok", "stub-tag")?;
        let (after_add, _) = client.request_detail_raw("req-stub-ok")?;
        if !after_add.tags.iter().any(|t| t.tag == "stub-tag") {
            return Err("gắn tag xong chi tiết không có tag".into());
        }
        client.remove_tag("req-stub-ok", "stub-tag")?;
        let (after_rm, _) = client.request_detail_raw("req-stub-ok")?;
        if after_rm.tags.iter().any(|t| t.tag == "stub-tag") {
            return Err("gỡ tag xong chi tiết vẫn còn tag".into());
        }
        Ok("list + add + verify + remove + verify".into())
    })();
    match tag_rt {
        Ok(d) => book.case("m3-tags-roundtrip", true, &d),
        Err(e) => book.case("m3-tags-roundtrip", false, &e),
    }

    // ---- M3: export 3 định dạng ----
    for fmt in ["csv", "jsonl", "json"] {
        match client.export(fmt, "requests", &query) {
            Ok(bytes) => {
                let head_ok = match fmt {
                    "csv" => bytes.starts_with(b"request_id"),
                    "json" => bytes.starts_with(b"[") || bytes.starts_with(b"{"),
                    _ => bytes.starts_with(b"{"),
                };
                book.case(
                    &format!("m3-export-{fmt}"),
                    !bytes.is_empty() && head_ok,
                    &format!("{} bytes", bytes.len()),
                );
            }
            Err(e) => book.case(&format!("m3-export-{fmt}"), false, &e),
        }
    }

    // ---- v0.1.2: facets cho số đếm chip ----
    match client.facets(&query.facets_variant()) {
        Ok(f) => {
            let ok = f.total == 5
                && f.outcome_count("success") == 1
                && f.outcome_count("final_error") == 1
                && f.outcome_count("recovered") == 1
                && f.outcome_count("gate_blocked_all") == 1
                && f.counters.has_warnings == 2
                && f.counters.has_drift == 1
                && f.counters.has_failover == 1;
            book.case("v12-facets", ok, &format!("total={} warnings={} drift={}", f.total, f.counters.has_warnings, f.counters.has_drift));
        }
        Err(e) => book.case("v12-facets", false, &e),
    }

    // ---- v0.1.2: CSRF — POST ticket TRẦN (không Origin) phải bị 403 ----
    {
        let raw = reqwest::blocking::Client::new()
            .post(format!("{base}/api/sse/ticket"))
            .json(&serde_json::json!({}))
            .send();
        match raw {
            Ok(resp) => {
                let status = resp.status();
                let body = resp.text().unwrap_or_default();
                let ok = status.as_u16() == 403 && body.contains("Same-origin CSRF failed");
                book.case("v12-sse-csrf-negative", ok, &format!("status={status} body={body:.60}"));
            }
            Err(e) => book.case("v12-sse-csrf-negative", false, &format!("{e}")),
        }
    }

    // ---- v0.1.2: SSE hỏng (stub control) -> cổng poll dự phòng mở ----
    book.case("v12-sse-fail-fallback", self_test_sse_fail(&base), "events 500 -> should_fallback_poll = true");

    // ---- sseins-a: payload SSE đầy đủ -> dòng chèn vẽ đủ tokens/đường đi;
    // payload thiếu (daemon cũ) -> không dựng được dòng (fallback). ----
    {
        let (ok, detail) = self_test_sseins_payload();
        book.case("sseins-full-payload-row", ok, &detail);
    }

    // ---- M4: SSE — ticket, connected + request_logged, server đóng ----
    book.case("m4-sse", self_test_sse(&base), "connected + request_logged + đóng stream");

    // ---- v0.1.3: SSE tự reconnect sau khi stub giết stream giữa chừng ----
    book.case("v13-sse-reconnect", self_test_sse_reconnect(&base), "stream bị đóng -> ticket MỚI (kèm header) -> connected lần 2");

    if book.failures == 0 {
        println!("SELF-TEST OK");
        0
    } else {
        eprintln!("SELF-TEST FAIL: {} case hỏng", book.failures);
        1
    }
}

/// Bật chế độ hỏng SSE trên stub qua /__control, kiểm: ticket vẫn xin được
/// nhưng mở stream thất bại, và hàm quyết định poll dự phòng (cùng hàm app
/// dùng trong update loop) trả true với trạng thái "SSE mất kết nối".
/// Luôn tắt lại chế độ hỏng trước khi trả về để case m4-sse sau chạy sạch.
fn self_test_sse_fail(base: &str) -> bool {
    let http = reqwest::blocking::Client::new();
    let set_fail = |on: bool| -> bool {
        http.post(format!("{base}/__control"))
            .json(&serde_json::json!({ "sse_fail": on }))
            .send()
            .map(|r| r.status().is_success())
            .unwrap_or(false)
    };
    if !set_fail(true) {
        return false;
    }
    let result = (|| {
        let client = ApiClient::new_sse(base).ok()?;
        let ticket = client.sse_ticket().ok()?; // ticket không bị ảnh hưởng
        if client.open_events(&ticket).is_ok() {
            return None; // stream mở được trong chế độ hỏng = sai
        }
        let gate = sse::PollGate {
            live_on: true,
            paused: false,
            connected: false,
            page: 1,
            panel_open: false,
            has_search: false,
            since_last_poll: std::time::Duration::from_secs(10),
        };
        if !sse::should_fallback_poll(&gate) {
            return None;
        }
        Some(())
    })();
    let reset_ok = set_fail(false);
    result.is_some() && reset_ok
}

/// v0.1.3 — kiểm vòng reconnect THẬT của app (sse::run_sse_loop): stub
/// phát connected + request_logged rồi ĐÓNG stream (EOF). Client phải tự
/// backoff, xin ticket MỚI (ticket stub dùng 1 lần + bắt buộc khai báo
/// same-origin — thiếu header là 403, không có connected lần 2) và nhận
/// `connected` lần hai. Đây là bằng chứng đường reconnect mang đúng cùng
/// bộ header như lần nối đầu. Timeout tổng 25s.
fn self_test_sse_reconnect(base: &str) -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};
    let (tx, rx) = std::sync::mpsc::channel::<sse::SseMsg>();
    let stop = Arc::new(AtomicBool::new(false));
    let stop2 = stop.clone();
    let base_owned = base.to_string();
    let handle = std::thread::spawn(move || {
        sse::run_sse_loop(base_owned, stop2, tx, Arc::new(Mutex::new(None)));
    });
    let mut connected = 0u32;
    let deadline = Instant::now() + Duration::from_secs(25);
    while Instant::now() < deadline && connected < 2 {
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(sse::SseMsg::Event(sse::SseEvent::Connected)) => connected += 1,
            Ok(_) => {}
            Err(_) => {}
        }
    }
    stop.store(true, Ordering::Relaxed);
    // Thread thoát khi thấy stop (vòng chính kiểm tra stop mỗi 250ms;
    // đang backoff thì tỉnh trong 100ms). Trần chờ 25s cho dư.
    let join_deadline = Instant::now() + Duration::from_secs(25);
    while !handle.is_finished() && Instant::now() < join_deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
    println!("sse reconnect detail: connected_count={connected}");
    connected >= 2
}

/// SSE self-test: xin ticket, đọc stream ở thread riêng, chờ nhận đủ
/// `connected` + `request_logged` và thấy stream đóng (để vòng reconnect
/// ở app có cơ hội chạy). Timeout tổng 15s.
fn self_test_sse(base: &str) -> bool {
    use std::io::{BufRead, BufReader};
    use std::sync::mpsc::channel;
    use std::time::Duration;
    let client = match ApiClient::new_sse(base) {
        Ok(c) => c,
        Err(_) => return false,
    };
    let ticket = match client.sse_ticket() {
        Ok(t) => t,
        Err(_) => return false,
    };
    let resp = match client.open_events(&ticket) {
        Ok(r) => r,
        Err(_) => return false,
    };
    let (tx, rx) = channel::<String>();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(resp);
        let mut parser = sse::SseParser::new();
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => {
                    let _ = tx.send("__CLOSED__".to_string());
                    break;
                }
                Ok(_) => {
                    if let Some(block) = parser.feed_line(line.trim_end_matches('\n')) {
                        let _ = tx.send(block.event.clone());
                    }
                }
                Err(_) => {
                    let _ = tx.send("__CLOSED__".to_string());
                    break;
                }
            }
        }
    });
    let mut got_connected = false;
    let mut got_logged = false;
    let mut closed = false;
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    while std::time::Instant::now() < deadline {
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(ev) => {
                if ev == "connected" {
                    got_connected = true;
                } else if ev == "request_logged" {
                    got_logged = true;
                } else if ev == "__CLOSED__" {
                    closed = true;
                    break;
                }
            }
            Err(_) => {}
        }
        if got_connected && got_logged && closed {
            break;
        }
    }
    println!("sse detail: connected={got_connected} request_logged={got_logged} closed={closed}");
    got_connected && got_logged && closed
}

/// sseins-a: parse payload `request_logged` ĐẦY ĐỦ của stub burst (đúng
/// shape daemon mới) -> `to_row` dựng được dòng và render-hàm hiển thị
/// đủ tokens/đường đi. Payload kiểu daemon cũ (thiếu timestamp/tokens)
/// -> `to_row() == None` (đường fallback throttle xử lý). Không cần mạng.
fn self_test_sseins_payload() -> (bool, String) {
    let full = r#"{"id":7000,"request_id":"req-sseins-burst-0","trace_id":"trace-burst-0","session_id":"sess-burst","turn_id":"turn-burst","client_id":"claude-code","client_label":"Claude Code","provider_id":"prov-a","leg_id":"A-1","model_id":"claude-sonnet-4-5","request_type":"TEXT_TOOL","src_proto":"anthropic","protocol":"openai","timestamp":1797348300.0,"outcome_category":"success","status_code":200,"final_error_class":null,"final_error_message":"","path_summary":"A-1 -> B-1","input_tokens":48200,"output_tokens":1200,"cached_tokens":36200,"total_tokens":49400,"cost_vnd":12500.0,"latency_ms":1234.0,"warning_count":0,"drift_count":0,"config_version":7,"tags":[{"tag":"stub-live"}],"limit_usage":[]}"#;
    let ev: models::RequestLoggedEvent = match serde_json::from_str(full) {
        Ok(v) => v,
        Err(e) => return (false, format!("parse full payload lỗi: {e}")),
    };
    let old = r#"{"id":1,"request_id":"req-old","trace_id":"t","session_id":"s","turn_id":"u","client_id":"c","provider_id":"p","leg_id":"A-1","model_id":"m","request_type":"TEXT_TOOL","src_proto":"anthropic","protocol":"openai","outcome_category":"success","status_code":200,"final_error_class":null,"cost_vnd":100.0,"latency_ms":10.0,"warning_count":0,"drift_count":0,"config_version":3}"#;
    let ev_old: models::RequestLoggedEvent = match serde_json::from_str(old) {
        Ok(v) => v,
        Err(e) => return (false, format!("parse old payload lỗi: {e}")),
    };
    let row = ev.to_row();
    let ok_row = row.as_ref().is_some_and(|r| {
        r.input_tokens == 48_200
            && r.output_tokens == 1_200
            && r.cached_tokens == 36_200
            && r.path_summary == "A-1 -> B-1"
            && r.leg_id == "A-1"
    });
    let tokens_text = row
        .as_ref()
        .map(|r| format::token_breakdown_text(r))
        .unwrap_or_default();
    let time_text = row
        .as_ref()
        .map(|r| format::format_time_line(r.timestamp))
        .unwrap_or_default();
    let ok = ok_row
        && tokens_text.contains("48,2k")
        && tokens_text.contains("36,2k")
        && ev_old.to_row().is_none()
        && !ev_old.is_full_row_payload();
    (
        ok,
        format!(
            "row_tokens={tokens_text} time={time_text} path=A-1 -> B-1 old_none={}",
            ev_old.to_row().is_none()
        ),
    )
}
