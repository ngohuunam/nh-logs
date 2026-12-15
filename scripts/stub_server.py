#!/usr/bin/env python3
"""Stub server cho nh-logs (M1–M4 + đợt v0.1.2): trả fixture đúng shape API
thật của NH Router — requests, chi tiết, diagnostics (wire_shape object +
string), turns + request con nạp đợt, tags, export 3 dạng, facets, SSE
ticket + stream sự kiện.

Đợt v0.1.2 mô hình ĐÚNG daemon thật v0.7.13 (probe qua bridge 2026-12-07):
- Mọi POST/DELETE thiếu khai báo same-origin (Origin khớp Host, hoặc
  Sec-Fetch-Site: same-origin, hoặc Referer khớp Host) -> 403
  {"detail":"Same-origin CSRF failed"} — đúng atom principal_auth.
- Ticket SSE dùng 1 lần: GET /api/events thiếu/sai ticket -> 401
  {"detail":"Missing, expired, or used SSE ticket"}.
- POST /__control {"sse_fail": true|false} bật/tắt chế độ hỏng SSE
  (/api/events -> 500) để self-test kiểm đường poll dự phòng.
- GET /api/logs/facets trả {total, outcomes[], counters{...}} như backend.
- Item có leg_id + limit_usage (chip "sess used/allow (max)") như daemon.

Shape gốc lấy từ ui/src/screens/screen-logs.ts của nh-router.
Chạy:  python3 scripts/stub_server.py [port]   (mặc định 18000)
"""
import json
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlparse, parse_qs, unquote

NOW = int(time.time())


def row(**kw):
    base = dict(
        request_id="req-stub-0000",
        session_id="sess-stub-1",
        turn_id="turn-1",
        timestamp=NOW,
        client_id="claude-code",
        client_label="Claude Code",
        request_type="TEXT_TOOL",
        model_id="claude-sonnet-4-5",
        src_proto="anthropic",
        protocol="openai",
        leg_id="A-1",
        limit_usage=[],
        path_summary="A-1",
        outcome_category="success",
        status_code=200,
        latency_ms=1234,
        input_tokens=48200,
        cached_tokens=36200,
        output_tokens=1200,
        total_tokens=49400,
        cost_vnd=12500.0,
        cache_pct=75.0,
        final_error_class=None,
        final_error_message="",
        warning_count=0,
        drift_count=0,
        route_reason="",
        tags=[],
    )
    base.update(kw)
    return base


ITEMS = [
    # 1) final_error 5xx — hết dây, nhuộm đỏ
    row(
        request_id="req-stub-final-error",
        timestamp=NOW - 60,
        leg_id="B-1",
        path_summary="A-1 -> B-1",
        outcome_category="final_error",
        status_code=502,
        final_error_class="5xx",
        final_error_message="上游服务暂时不可用，请稍后重试 (request id: abc123)",
        latency_ms=30123,
        cost_vnd=0.0,
        drift_count=1,
        tags=[{"tag": "can-xem"}],
    ),
    # 2) recovered — failover cứu được
    row(
        request_id="req-stub-recovered",
        timestamp=NOW - 300,
        path_summary="A-1 -> B-1",
        outcome_category="recovered",
        status_code=200,
        final_error_class="5xx",
        final_error_message="A-1 lỗi 502, đã chuyển B-1",
        latency_ms=8421,
        warning_count=1,
    ),
    # 3) gate_blocked_all — cổng chặn, không tính lỗi
    row(
        request_id="req-stub-gate",
        timestamp=NOW - 600,
        request_type="VISION",
        path_summary="A-2 (gate)",
        outcome_category="gate_blocked_all",
        status_code=403,
        final_error_class=None,
        final_error_message="Leg A-2 chặn request VISION",
        input_tokens=0,
        cached_tokens=0,
        output_tokens=0,
        total_tokens=0,
        cost_vnd=0.0,
        cache_pct=None,
        latency_ms=12,
    ),
    # 4) ok thường — kèm limit_usage session như daemon thật (chip sess)
    row(
        request_id="req-stub-ok",
        timestamp=NOW - 900,
        warning_count=1,
        limit_usage=[dict(level="provider", target_id="prov-x", target_label="X",
                          allow=104, max=105, scope="session", used=63,
                          exceeded=False)],
    ),
    # 5) client_4xx — lỗi phía client, badge xám
    row(
        request_id="req-stub-client-4xx",
        timestamp=NOW - 1200,
        outcome_category="client_4xx",
        status_code=400,
        final_error_class="4xx",
        final_error_message="Payload thiếu trường messages",
        input_tokens=0,
        cached_tokens=0,
        output_tokens=0,
        total_tokens=0,
        cost_vnd=0.0,
        cache_pct=None,
        latency_ms=45,
    ),
]

BY_ID = {i["request_id"]: i for i in ITEMS}

# v0.1.14 (test scroll): STUB_ITEMS=N để nhân bản dòng (mặc định giữ 5
# dòng gốc cho self-test). Dòng nhân có request_id/timestamp riêng.
import os as _os
_n = int(_os.environ.get("STUB_ITEMS", "0"))
if _n > len(ITEMS):
    _base = list(ITEMS)
    for _k in range(_n - len(ITEMS)):
        _r = dict(_base[_k % len(_base)])
        _r["request_id"] = f"req-stub-dup-{_k}"
        _r["id"] = 9000 + _k
        _r["timestamp"] = NOW - 3600 - _k * 137
        ITEMS.append(_r)
    BY_ID.update({i["request_id"]: i for i in ITEMS})


ALL_TAGS = {"can-xem", "da-xu-ly", "stub-live"}


def attempts_for(item):
    oc = item["outcome_category"]
    if oc == "final_error":
        return [
            dict(attempt_no=1, leg_id="A-1", provider_id="prov-a", model_id=item["model_id"],
                 dst_proto="openai", key_masked="sk-…1234", status_code=502,
                 attempt_kind="upstream", error_class="5xx", latency_ms=15000,
                 script_action="failover", gate_reason=None,
                 error_message="Upstream A-1 trả 502"),
            dict(attempt_no=2, leg_id="B-1", provider_id="prov-b", model_id=item["model_id"],
                 dst_proto="openai", key_masked="sk-…9876", status_code=502,
                 attempt_kind="upstream", error_class="5xx", latency_ms=15123,
                 script_action=None, gate_reason=None,
                 error_message="Upstream B-1 trả 502 Bad Gateway"),
        ]
    if oc == "recovered":
        return [
            dict(attempt_no=1, leg_id="A-1", provider_id="prov-a", model_id=item["model_id"],
                 dst_proto="openai", key_masked="sk-…1234", status_code=502,
                 attempt_kind="upstream", error_class="5xx", latency_ms=4000,
                 script_action="failover", gate_reason=None,
                 error_message="Upstream A-1 trả 502"),
            dict(attempt_no=2, leg_id="B-1", provider_id="prov-b", model_id=item["model_id"],
                 dst_proto="openai", key_masked="sk-…9876", status_code=200,
                 attempt_kind="upstream", error_class=None, latency_ms=4421,
                 script_action=None, gate_reason=None, error_message=None),
        ]
    if oc == "gate_blocked_all":
        return [
            dict(attempt_no=1, leg_id="A-2", provider_id="prov-a", model_id=item["model_id"],
                 dst_proto="openai", key_masked="sk-…1234", status_code=None,
                 attempt_kind="gate_blocked", error_class=None, latency_ms=12,
                 script_action=None, gate_reason="Thiếu năng lực VISION", error_message=None),
        ]
    return [
        dict(attempt_no=1, leg_id="A-1", provider_id="prov-a", model_id=item["model_id"],
             dst_proto="openai", key_masked="sk-…1234", status_code=item["status_code"],
             attempt_kind="upstream", error_class=None, latency_ms=item["latency_ms"],
             script_action=None, gate_reason=None, error_message=None),
    ]


WIRE_OBJ = dict(
    mode="stream_sse",
    src_proto="anthropic",
    dst_proto="openai",
    ok=False,
    healed_frames=1,
    error_stage=dict(code="upstream_res", label="Upstream Res"),
    stages=dict(
        client_req=dict(protocol="anthropic", message_count=3, tool_count=2,
                        has_thinking_cfg=True,
                        top_keys=["model", "messages", "tools", "system", "max_tokens", "stream"],
                        timeline=[dict(ev="message_start", count=1)]),
        upstream_req=dict(protocol="openai", message_count=3, content_count=5,
                          top_keys=["model", "messages", "tools"]),
        upstream_res=dict(protocol="openai", frame_count=41, terminal_seen=False,
                          status_code=200,
                          anomalies=[dict(stage="upstream_res", code="MISSING_TERMINAL",
                                          detail="Thiếu sự kiện terminal ở cuối luồng", healed=True)],
                          timeline=[dict(ev="chunk", count=40), dict(ev="error", count=1)]),
        client_res=dict(protocol="anthropic", frame_count=43, terminal_seen=True,
                        choice_count=1, stop_reason="end_turn"),
    ),
    anomalies=[dict(stage="upstream_res", code="MISSING_TERMINAL",
                    detail="Thiếu sự kiện terminal ở cuối luồng", healed=True)],
)

WIRE_STR = json.dumps(dict(
    mode="json",
    ok=True,
    healed_frames=0,
    stages=dict(
        client_req=dict(protocol="anthropic", message_count=2),
        upstream_req=dict(protocol="openai", message_count=2),
        upstream_res=dict(protocol="openai", status_code=200, choice_count=1, stop_reason="end_turn"),
        client_res=dict(protocol="anthropic", status_code=200, choice_count=1),
    ),
    anomalies=[],
))


def diagnostics_for(item):
    rid = item["request_id"]
    if rid == "req-stub-final-error":
        events = [
            dict(id=1, ts_utc="2026-12-07T12:00:00Z", severity="INFO",
                 category="routing", event_code="NH_ROUTE_DECISION",
                 source="router", field=None, spec_ref=None,
                 message_redacted="Đã chọn leg A-1 theo template", wire_shape=None),
            dict(id=2, ts_utc="2026-12-07T12:00:01Z", severity="WARNING",
                 category="wire", event_code="NH_WIRE_TRACE",
                 source="bridge", field=None, spec_ref=None,
                 message_redacted=None, wire_shape=WIRE_OBJ),
            dict(id=3, ts_utc="2026-12-07T12:00:02Z", severity="WARNING",
                 category="wire", event_code="NH_WIRE_ANOMALY",
                 source="bridge", field=None, spec_ref=None,
                 message_redacted=None, wire_shape=None),
        ]
        return dict(request_id=rid, trace_id="trace-stub-final-error",
                    diagnostics=events, summary=dict(anomaly_count=1))
    if rid == "req-stub-recovered":
        events = [
            dict(id=1, ts_utc="2026-12-07T11:55:00Z", severity="INFO",
                 category="wire", event_code="NH_WIRE_TRACE",
                 source="bridge", field=None, spec_ref=None,
                 message_redacted=None, wire_shape=WIRE_STR),
        ]
        return dict(request_id=rid, trace_id="trace-stub-recovered",
                    diagnostics=events, summary=dict())
    return dict(request_id=rid, trace_id=f"trace-{rid}", diagnostics=[], summary=dict())


def turn(**kw):
    base = dict(
        session_id="sess-turn-1",
        turn_id="turn-a",
        started_at=NOW - 1800,
        client_id="claude-code",
        client_label="Claude Code",
        request_count=3,
        request_types=["TEXT_TOOL"],
        src_proto="anthropic",
        protocol="openai",
        input_tokens=9000,
        cached_tokens=5000,
        output_tokens=800,
        total_tokens=9800,
        latency_ms=5200,
        cost_vnd=8400.0,
        cache_pct=55.0,
        turn_status="ok",
        recovered_count=0,
        warning_count=0,
        drift_count=0,
        error_classes=[],
        gate_blocked_count=0,
        client_4xx_count=0,
        unassigned_count=0,
        client_disabled_count=0,
        disconnected_count=0,
        tags=[],
    )
    base.update(kw)
    return base


TURNS = [
    turn(session_id="sess-big", turn_id="turn-big", started_at=NOW - 3600,
         request_count=25, turn_status="error", error_classes=["timeout"],
         recovered_count=1, input_tokens=250000, cached_tokens=150000,
         output_tokens=9000, total_tokens=259000, cost_vnd=98000.0,
         cache_pct=60.0, latency_ms=45000),
    turn(session_id="sess-turn-2", turn_id="turn-b", started_at=NOW - 2400,
         request_count=3, recovered_count=1),
    turn(session_id="sess-turn-3", turn_id="turn-c", started_at=NOW - 1200,
         request_count=2, gate_blocked_count=2, request_types=["VISION"],
         tags=[{"tag": "da-xu-ly"}]),
]


def turn_children(t):
    n = t["request_count"]
    out = []
    for i in range(n):
        oc = "ok"
        if t["turn_id"] == "turn-big" and i == 0:
            oc = "final_error"
        elif t["turn_id"] == "turn-b" and i == 0:
            oc = "recovered"
        out.append(row(
            request_id=f"req-{t['turn_id']}-{i + 1:02d}",
            session_id=t["session_id"],
            turn_id=t["turn_id"],
            timestamp=int(t["started_at"]) + i * 30,
            outcome_category=oc,
            status_code=502 if oc == "final_error" else 200,
            final_error_class="timeout" if oc == "final_error" else None,
            final_error_message="Upstream timeout" if oc == "final_error" else "",
            path_summary="A-1 -> B-1" if oc != "ok" else "A-1",
        ))
    return out


# Trạng thái stub: ticket SSE đã cấp (dùng 1 lần) + công tắc hỏng SSE.
TICKETS = set()
TICKET_SEQ = [0]
CONTROL = {"sse_fail": False, "inject_error": False}

# --- sseins measure (sửa local có ghi rõ trong M1-REPORT §43): đếm GET
# /api/logs để đo bão sự kiện SSE; burst phát `request_logged` payload
# ĐẦY ĐỦ theo lệnh điều khiển. Mặc định (không bật) hành vi cũ nguyên vẹn.
GET_LOG_COUNTS = {"requests": 0, "turns": 0, "facets": 0, "logs_total": 0, "since_seq": 0}
GET_SEQ = [0]
BURST = {"armed": False, "count": 0, "sent": 0, "next_id": 0}
# --- sseins-b measure: log tung GET /api/logs (tuyet doi + tuong doi) va
# vong doi SSE (open/burst/close) de tach nguon; che do hold (opt-in, mac
# dinh tat) giu stream mo + keepalive 2s va nhan burst giua stream qua
# /__control {"sseins_burst_midstream": true}; {"sseins_hold_close": true}
# dong stream hold hien tai (app reconnect -> do reconcile mot lan).
GET_LOCK = threading.Lock()
GET_ENTRIES = []
T0 = time.time()
SSE_SEQ = [0]
HOLD_QUEUE = []
HOLD_CLOSE = {"pending": False}


def _entry(kind, **kw):
    e = dict(kind=kind, t=round(time.time() - T0, 3), abs=round(time.time(), 3))
    e.update(kw)
    with GET_LOCK:
        GET_ENTRIES.append(e)
        if len(GET_ENTRIES) > 5000:
            del GET_ENTRIES[:1000]


def _count_get(bucket, path=""):
    with GET_LOCK:
        GET_SEQ[0] += 1
        GET_LOG_COUNTS[bucket] += 1
        GET_LOG_COUNTS["logs_total"] += 1
        seq = GET_SEQ[0]
    _entry("get", seq=seq, bucket=bucket, path=path)


def full_sse_payload(idx):
    """Payload request_logged bundle v0.8.25 (dinh chinh coordinator):
    truong phang + schema_version/published_at + request (dong Requests
    day du) + prompt (dong Luot) + session."""
    req = row(
        request_id=f"req-sseins-burst-{idx}", timestamp=NOW + idx,
        session_id="sess-burst", turn_id="turn-burst",
        path_summary="A-1 -> B-1", tags=[dict(tag="stub-live")],
        limit_usage=[dict(level="provider", target_id="prov-a",
                          target_label="Prov A", allow=104, max=105,
                          scope="session", used=63, exceeded=False)],
    )
    req["id"] = 7000 + idx
    req["trace_id"] = f"trace-burst-{idx}"
    prm = turn(
        session_id="sess-burst", turn_id="turn-burst",
        started_at=NOW + idx, request_count=1,
        tags=[dict(tag="stub-live")],
    )
    sess = dict(session_id="sess-burst", client_id="claude-code",
                client_label="Claude Code")
    return dict(
        id=7000 + idx, request_id=f"req-sseins-burst-{idx}",
        trace_id=f"trace-burst-{idx}", session_id="sess-burst",
        turn_id="turn-burst", client_id="claude-code",
        provider_id="prov-a", leg_id="A-1",
        model_id="claude-sonnet-4-5", request_type="TEXT_TOOL",
        src_proto="anthropic", protocol="openai",
        outcome_category="success", status_code=200,
        final_error_class=None, cost_vnd=12500.0, latency_ms=1234.0,
        warning_count=0, drift_count=0, config_version=7,
        schema_version=1, published_at="2026-12-15T15:00:00Z",
        request=req, prompt=prm, session=sess,
    )


def filter_items(qs):
    """Lọc ITEMS theo query — dùng chung cho /api/logs/requests và /facets.
    Mô hình gần đúng các param daemon v0.7.13 (has_failover ≈ recovered)."""
    items = list(ITEMS)
    if CONTROL["inject_error"]:
        items.insert(0, row(request_id="req-injected-1", timestamp=NOW + 600,
                            outcome_category="final_error", status_code=502,
                            final_error_class="5xx",
                            final_error_message="Injected live error (stub control)",
                            path_summary="A-1 -> B-1"))
    outcome = qs.get("outcome", [""])[0]
    if outcome:
        if outcome == "200":
            items = [i for i in items if i["status_code"] == 200]
        elif outcome == "gate_blocked_only":
            items = [i for i in items if i["outcome_category"] == "gate_blocked_all"]
        else:
            items = [i for i in items if i["outcome_category"] == outcome]
    leg = qs.get("leg_id", [""])[0]
    if leg:
        items = [i for i in items if leg in i["path_summary"]]
    tag = qs.get("tag", [""])[0]
    if tag:
        items = [i for i in items if any(t["tag"] == tag for t in i["tags"])]
    since_ts = qs.get("since_ts", [""])[0]
    if since_ts:
        try:
            items = [i for i in items if i["timestamp"] >= float(since_ts)]
        except ValueError:
            pass
    def flag(name):
        return qs.get(name, [""])[0] in ("1", "true")
    if flag("has_failover"):
        items = [i for i in items if i["outcome_category"] == "recovered"]
    if flag("has_drift"):
        items = [i for i in items if (i.get("drift_count") or 0) > 0]
    if flag("has_warnings"):
        items = [i for i in items if (i.get("warning_count") or 0) > 0]
    if flag("has_turn_limit"):
        items = []
    if flag("has_rc11_recovery"):
        items = []
    if flag("protocol_bridged"):
        items = [i for i in items if i.get("src_proto") != i.get("protocol")]
    if flag("exclude_disconnected"):
        items = [i for i in items if i["status_code"] != 499]
    return items


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):  # im lặng
        pass

    def _csrf_ok(self):
        """Mô hình verify_same_origin_csrf của daemon: POST/DELETE cần ít
        nhất một khai báo same-origin khớp Host."""
        host = self.headers.get("Host", "")
        if not host:
            return False
        origin = self.headers.get("Origin")
        if origin and urlparse(origin).netloc == host:
            return True
        if (self.headers.get("Sec-Fetch-Site") or "") == "same-origin":
            return True
        referer = self.headers.get("Referer")
        if referer and urlparse(referer).netloc == host:
            return True
        return False

    def _csrf_fail(self):
        return self._json(dict(detail="Same-origin CSRF failed"), 403)

    def _json(self, obj, code=200):
        body = json.dumps(obj).encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def _raw(self, body: bytes, content_type: str):
        self.send_response(200)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    # ---------- GET ----------
    def do_GET(self):
        u = urlparse(self.path)
        qs = parse_qs(u.query)
        path = u.path
        if path == "/health":
            return self._json(dict(status="ok", version="0.3.7", routing_version=42,
                                   catalog_revision=7, active_streams=3))
        if path == "/api/logs/requests":
            _count_get("requests", self.path)
            items = filter_items(qs)
            page_size = int(qs.get("page_size", ["50"])[0])
            page = int(qs.get("page", ["1"])[0])
            total = len(items)
            start = (page - 1) * page_size
            return self._json(dict(total=total,
                                   summary=dict(cache_hit_pct=61.0, total_cost_vnd=412600.0),
                                   items=items[start:start + page_size]))
        if path == "/api/logs/facets":
            _count_get("facets", self.path)
            items = filter_items(qs)
            outcomes = {}
            for i in items:
                outcomes[i["outcome_category"]] = outcomes.get(i["outcome_category"], 0) + 1
            counters = dict(
                has_failover=sum(1 for i in items if i["outcome_category"] == "recovered"),
                has_drift=sum(1 for i in items if (i.get("drift_count") or 0) > 0),
                has_warnings=sum(1 for i in items if (i.get("warning_count") or 0) > 0),
                has_turn_limit=0,
                has_rc11_recovery=0,
                protocol_bridged=sum(1 for i in items if i.get("src_proto") != i.get("protocol")),
                disconnected=sum(1 for i in items if i["status_code"] == 499),
            )
            return self._json(dict(
                total=len(items),
                outcomes=[dict(value=k, count=v) for k, v in
                          sorted(outcomes.items(), key=lambda kv: -kv[1])],
                counters=counters,
                legs=[dict(value="A-1", count=len(items))],
                tags=[],
            ))
        if path == "/__control":
            # sseins measure: ?reset=1 xoá bộ đếm; ?stats=1 trả số đếm hiện tại.
            # sseins-b: ?mark=<label> ghi moc thoi gian vao GET_ENTRIES.
            if qs.get("mark", [""])[0]:
                _entry("mark", label=qs["mark"][0])
                return self._json(dict(ok=True, marked=qs["mark"][0]))
            if qs.get("reset", [""])[0] == "1":
                GET_LOG_COUNTS.update(
                    dict(requests=0, turns=0, facets=0, logs_total=0,
                         since_seq=GET_SEQ[0]))
                with GET_LOCK:
                    GET_ENTRIES.clear()
                _entry("mark", label="reset")
                return self._json(dict(ok=True, **GET_LOG_COUNTS))
            if qs.get("stats", [""])[0] == "1":
                delta = GET_SEQ[0] - GET_LOG_COUNTS["since_seq"]
                with GET_LOCK:
                    entries = list(GET_ENTRIES)
                return self._json(dict(ok=True, seq=GET_SEQ[0],
                                       **GET_LOG_COUNTS,
                                       logs_since_reset=delta,
                                       entries=entries))
            return self._json(dict(ok=True, sse_fail=CONTROL["sse_fail"]))
        if path == "/api/logs/turns":
            _count_get("turns", self.path)
            page_size = int(qs.get("page_size", ["50"])[0])
            page = int(qs.get("page", ["1"])[0])
            total = len(TURNS)
            start = (page - 1) * page_size
            return self._json(dict(total=total,
                                   summary=dict(avg_cache_pct=58.0, avg_cost_per_turn_vnd=4210.0),
                                   items=TURNS[start:start + page_size]))
        if path.startswith("/api/logs/turns/") and path.endswith("/requests"):
            parts = path.strip("/").split("/")
            # api/logs/turns/{session}/{turn}/requests
            sid, tid = unquote(parts[3]), unquote(parts[4])
            t = next((x for x in TURNS if x["session_id"] == sid and x["turn_id"] == tid), None)
            if t is None:
                return self._json(dict(detail="Turn not found (stub)"), 404)
            children = turn_children(t)
            offset = int(qs.get("offset", ["0"])[0])
            limit = int(qs.get("limit", ["10"])[0])
            return self._json(dict(items=children[offset:offset + limit],
                                   turn_totals=dict(cnt=len(children))))
        if path == "/api/logs/tags":
            return self._json(dict(tags=[dict(tag=t) for t in sorted(ALL_TAGS)]))
        if path == "/api/logs/export":
            fmt = qs.get("format", ["jsonl"])[0]
            view = qs.get("view", ["requests"])[0]
            data = ITEMS if view == "requests" else TURNS
            if fmt == "csv":
                if view == "requests":
                    lines = ["request_id,timestamp,client_id,model_id,status_code,outcome_category,cost_vnd"]
                    lines += [f"{i['request_id']},{i['timestamp']},{i['client_id']},{i['model_id']},{i['status_code']},{i['outcome_category']},{i['cost_vnd']}" for i in data]
                else:
                    lines = ["session_id,turn_id,started_at,request_count,turn_status,cost_vnd"]
                    lines += [f"{i['session_id']},{i['turn_id']},{i['started_at']},{i['request_count']},{i['turn_status']},{i['cost_vnd']}" for i in data]
                return self._raw(("\n".join(lines) + "\n").encode("utf-8"), "text/csv; charset=utf-8")
            if fmt == "json":
                return self._raw(json.dumps(data).encode("utf-8"), "application/json; charset=utf-8")
            body = "\n".join(json.dumps(i) for i in data) + "\n"
            return self._raw(body.encode("utf-8"), "application/x-ndjson; charset=utf-8")
        if path.startswith("/api/logs/requests/"):
            parts = path.strip("/").split("/")
            rid = unquote(parts[3])
            item = BY_ID.get(rid)
            if item is None and rid.startswith("req-turn-"):
                # request con của lượt: tổng hợp chi tiết từ item mẫu
                item = dict(ITEMS[1])
                item["request_id"] = rid
            if item is None:
                return self._json(dict(detail="Request not found (stub)"), 404)
            if len(parts) == 5 and parts[4] == "diagnostics":
                return self._json(diagnostics_for(item))
            detail = dict(item)
            detail["attempts"] = attempts_for(item)
            detail["route_reason"] = "Template mặc định của client"
            detail["trace_id"] = f"trace-{rid}"
            return self._json(detail)
        if path == "/api/events":
            if CONTROL["sse_fail"]:
                return self._json(dict(detail="SSE stream disabled (stub control)"), 500)
            ticket = qs.get("ticket", [""])[0]
            if ticket not in TICKETS:
                return self._json(dict(detail="Missing, expired, or used SSE ticket"), 401)
            TICKETS.discard(ticket)  # dùng 1 lần như daemon thật
            return self._sse()
        return self._json(dict(detail="Not found (stub)"), 404)

    # ---------- SSE ----------
    def _sse(self):
        SSE_SEQ[0] += 1
        myseq = SSE_SEQ[0]
        _entry("sse_open", stream=myseq, hold=bool(CONTROL.get("hold")),
               burst_armed=bool(BURST["armed"]))
        self.close_connection = True
        body_first = b'event: connected\ndata: {"ok": true}\n\n'
        payload = dict(request_id="req-live-final", outcome_category="final_error",
                       client_id="claude-code", client_label="Claude Code",
                       model_id="claude-sonnet-4-5", timestamp=NOW,
                       status_code=502, final_error_class="5xx",
                       final_error_message="Upstream B-1 trả 502 (live)",
                       path_summary="A-1 -> B-1")
        body_second = ("event: request_logged\ndata: " + json.dumps(payload) + "\n\n").encode("utf-8")
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Cache-Control", "no-cache")
        self.send_header("Connection", "close")
        self.end_headers()
        try:
            self.wfile.write(body_first)
            self.wfile.flush()
            if BURST["armed"]:
                # sseins measure: giữ stream mở và bắn burst payload ĐẦY ĐỦ
                # (giãn 10ms như bão sự kiện); giữ kết nối thêm ~12s để
                # cửa sổ đo 10 giây chạy trọn trên cùng một stream.
                total = BURST["count"]
                sent = 0
                start_id = BURST["next_id"]
                for k in range(total):
                    p = full_sse_payload(start_id + k)
                    blk = ("event: request_logged\ndata: "
                           + json.dumps(p) + "\n\n").encode("utf-8")
                    self.wfile.write(blk)
                    self.wfile.flush()
                    sent += 1
                    time.sleep(0.01)
                BURST["sent"] = sent
                BURST["next_id"] = start_id + total
                BURST["armed"] = False
                _entry("sse_burst_sent", stream=myseq, count=sent,
                       start_id=start_id)
                # Giu stream 22s: cua so do 10s nam tron trong 1 stream,
                # khong dinh reconnect/reconcile vao so do.
                time.sleep(22)
                _entry("sse_close", stream=myseq, reason="burst_hold_end",
                       sent=BURST["sent"])
                return
            if CONTROL.get("hold"):
                # sseins-b hold: giu stream, keepalive 2s, xa burst giua
                # stream tu HOLD_QUEUE; dong khi co lenh hold_close.
                sent = 0
                deadline = time.time() + 180
                while time.time() < deadline:
                    while HOLD_QUEUE:
                        blk = HOLD_QUEUE.pop(0)
                        self.wfile.write(blk)
                        self.wfile.flush()
                        sent += 1
                        _entry("sse_burst_sent", stream=myseq, count=sent,
                               midstream=True)
                    if HOLD_CLOSE["pending"]:
                        HOLD_CLOSE["pending"] = False
                        _entry("sse_close", stream=myseq,
                               reason="hold_close_control", sent=sent)
                        return
                    self.wfile.write(b": keepalive\n\n")
                    self.wfile.flush()
                    time.sleep(2)
                _entry("sse_close", stream=myseq, reason="hold_timeout",
                       sent=sent)
                return
            time.sleep(0.7)
            self.wfile.write(body_second)
            self.wfile.flush()
            time.sleep(0.7)
            _entry("sse_close", stream=myseq, reason="default_end")
        except (BrokenPipeError, ConnectionResetError):
            _entry("sse_close", stream=myseq, reason="broken_pipe")
            pass

    # ---------- POST ----------
    def do_POST(self):
        u = urlparse(self.path)
        path = u.path
        if path == "/__control":
            length = int(self.headers.get("Content-Length") or 0)
            raw = self.rfile.read(length) if length else b"{}"
            try:
                body = json.loads(raw.decode("utf-8"))
            except Exception:
                return self._json(dict(detail="Body không hợp lệ (stub)"), 400)
            if "sse_fail" in body:
                CONTROL["sse_fail"] = bool(body["sse_fail"])
            if "inject_error" in body:
                CONTROL["inject_error"] = bool(body["inject_error"])
            if "sseins_burst" in body:
                BURST["armed"] = True
                BURST["count"] = int(body.get("sseins_burst_count", 100))
                BURST["sent"] = 0
                _entry("control", burst_armed=True, count=BURST["count"])
            if "sseins_hold" in body:
                CONTROL["hold"] = bool(body["sseins_hold"])
                _entry("control", hold=CONTROL["hold"])
            if "sseins_hold_close" in body:
                HOLD_CLOSE["pending"] = True
                _entry("control", hold_close=True)
            if "sseins_burst_midstream" in body:
                n = int(body.get("sseins_burst_count", 20))
                start_id = BURST["next_id"]
                for k in range(n):
                    pp = full_sse_payload(start_id + k)
                    HOLD_QUEUE.append(("event: request_logged\ndata: "
                                       + json.dumps(pp) + "\n\n").encode("utf-8"))
                BURST["next_id"] = start_id + n
                BURST["sent"] = 0
                _entry("control", midstream_burst=n, start_id=start_id)
            return self._json(dict(ok=True, sse_fail=CONTROL["sse_fail"],
                                   inject_error=CONTROL["inject_error"],
                                   burst=dict(BURST)))
        if path == "/api/sse/ticket":
            length = int(self.headers.get("Content-Length") or 0)
            if length:
                self.rfile.read(length)
            if not self._csrf_ok():
                return self._csrf_fail()
            TICKET_SEQ[0] += 1
            ticket = f"stub-ticket-{TICKET_SEQ[0]}"
            TICKETS.add(ticket)
            return self._json(dict(ticket=ticket))
        if path.startswith("/api/logs/requests/") and path.endswith("/tags"):
            # T-AUTH-3 (mô hình stub): write mang header auth bị từ chối —
            # đúng hành vi backend khi NH_ADMIN_TOKEN chưa đặt.
            if self.headers.get("Authorization") or self.headers.get("x-api-key"):
                return self._json(dict(detail="Stub: backend từ chối write mang header auth khi NH_ADMIN_TOKEN chưa đặt"), 403)
            if not self._csrf_ok():
                return self._csrf_fail()
            parts = path.strip("/").split("/")
            rid = unquote(parts[3])
            item = BY_ID.get(rid)
            if item is None:
                return self._json(dict(detail="Request not found (stub)"), 404)
            length = int(self.headers.get("Content-Length") or 0)
            raw = self.rfile.read(length) if length else b"{}"
            try:
                tag = json.loads(raw.decode("utf-8")).get("tag", "")
            except Exception:
                return self._json(dict(detail="Body không hợp lệ (stub)"), 400)
            if not tag or len(tag) > 64:
                return self._json(dict(detail="Tag không hợp lệ: tối đa 64 ký tự (stub)"), 422)
            if not any(t["tag"] == tag for t in item["tags"]):
                item["tags"].append(dict(tag=tag))
            ALL_TAGS.add(tag)
            return self._json(dict(ok=True, tags=item["tags"]))
        return self._json(dict(detail="Not found (stub)"), 404)

    # ---------- DELETE ----------
    def do_DELETE(self):
        u = urlparse(self.path)
        path = u.path
        if path.startswith("/api/logs/requests/") and "/tags/" in path:
            if self.headers.get("Authorization") or self.headers.get("x-api-key"):
                return self._json(dict(detail="Stub: backend từ chối write mang header auth khi NH_ADMIN_TOKEN chưa đặt"), 403)
            if not self._csrf_ok():
                return self._csrf_fail()
            parts = path.strip("/").split("/")
            rid = unquote(parts[3])
            tag = unquote(parts[5])
            item = BY_ID.get(rid)
            if item is None:
                return self._json(dict(detail="Request not found (stub)"), 404)
            item["tags"] = [t for t in item["tags"] if t["tag"] != tag]
            return self._json(dict(ok=True, tags=item["tags"]))
        return self._json(dict(detail="Not found (stub)"), 404)


if __name__ == "__main__":
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 18000
    ThreadingHTTPServer(("127.0.0.1", port), Handler).serve_forever()
