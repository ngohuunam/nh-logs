//! Dịch thông báo lỗi ngoại ngữ sang tiếng Việt (v0.1.20, chủ chọn
//! "chỉ hiện nút Dịch, bấm mới dịch" ngày 2026-12-11; cùng ngày chủ
//! yêu cầu thêm Bing Translator và endpoint AI cấu hình được).
//!
//! Ba nhà cung cấp, chọn trong Cấu hình:
//! - **Google**: endpoint miễn phí `translate.googleapis.com` (không
//!   API key, tự nhận diện ngôn ngữ).
//! - **Bing**: luồng web của Bing Translator (lấy token chống lạm dụng
//!   từ trang translator rồi POST `ttranslatev3`; không API key).
//! - **AI**: endpoint tương thích OpenAI chat-completions do chủ cấu
//!   hình (URL + key + model) — ví dụ chính NH Router của chủ.
//!
//! Chỉ nội dung thông báo lỗi của provider được gửi đi khi chủ bấm nút;
//! không có prompt/response nào (app vẫn Zero-Content). Google/Bing là
//! endpoint không chính thức: nếu bị đổi/chặn, nút Dịch báo lỗi rõ ràng
//! thay vì treo.

use std::time::Duration;

const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36";

/// Cấu hình dịch lấy từ Config tại thời điểm bấm nút.
#[derive(Clone, Debug)]
pub struct TranslateConfig {
    pub provider: String,
    pub ai_url: String,
    pub ai_key: String,
    pub ai_model: String,
    /// "chat" (chat completions) hoặc "responses" (Responses API).
    pub ai_protocol: String,
}

/// Dịch `text` sang tiếng Việt theo nhà cung cấp đã chọn.
pub fn translate_to_vi(cfg: &TranslateConfig, text: &str) -> Result<String, String> {
    match cfg.provider.as_str() {
        "bing" => translate_bing(text),
        "ai" => translate_ai(cfg, text),
        _ => translate_google(text),
    }
}

fn http_client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| format!("Không tạo được kết nối dịch: {}", e.without_url()))
}

// ---------------------------------------------------------------- Google

fn translate_google(text: &str) -> Result<String, String> {
    // NH_LOGS_TRANSLATE_URL: ghi đè endpoint (mặc định Google) — dùng
    // để test với stub cục bộ, hoặc khi Google đổi endpoint.
    let base = std::env::var("NH_LOGS_TRANSLATE_URL").unwrap_or_else(|_| {
        "https://translate.googleapis.com/translate_a/single?client=gtx&sl=auto&tl=vi&dt=t"
            .to_string()
    });
    let url = format!("{base}&q={}", percent_encode(text));
    let resp = http_client()?
        .get(&url)
        .header("User-Agent", BROWSER_UA)
        .send()
        .map_err(|e| format!("Không gọi được Google Translate: {}", e.without_url()))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("Google Translate trả HTTP {}", status.as_u16()));
    }
    let body = resp
        .text()
        .map_err(|e| format!("Đọc phản hồi dịch lỗi: {}", e.without_url()))?;
    parse_google(&body)
}

/// Phản hồi dạng `[[["bản dịch","bản gốc",...],...],null,"zh-CN",...]`:
/// nối mọi đoạn dịch ở phần tử [0].
fn parse_google(body: &str) -> Result<String, String> {
    let v: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("Phản hồi dịch không phải JSON: {e}"))?;
    let segments = v
        .get(0)
        .and_then(|s| s.as_array())
        .ok_or_else(|| "Phản hồi dịch thiếu đoạn dịch".to_string())?;
    let mut out = String::new();
    for seg in segments {
        if let Some(t) = seg.get(0).and_then(|t| t.as_str()) {
            out.push_str(t);
        }
    }
    if out.trim().is_empty() {
        return Err("Google Translate trả bản dịch rỗng".to_string());
    }
    Ok(out)
}

// ------------------------------------------------------------------ Bing

fn translate_bing(text: &str) -> Result<String, String> {
    let client = http_client()?;
    // Bước 1: lấy token chống lạm dụng + IG từ trang Bing Translator.
    let page = client
        .get("https://www.bing.com/translator")
        .header("User-Agent", BROWSER_UA)
        .send()
        .map_err(|e| format!("Không mở được Bing Translator: {}", e.without_url()))?;
    if !page.status().is_success() {
        return Err(format!(
            "Bing Translator trả HTTP {}",
            page.status().as_u16()
        ));
    }
    let html = page
        .text()
        .map_err(|e| format!("Đọc trang Bing lỗi: {}", e.without_url()))?;
    let (key, token, ig) = parse_bing_page(&html)?;
    // Bước 2: POST ttranslatev3.
    let url = format!(
        "https://www.bing.com/ttranslatev3?isVertical=1&IG={ig}&IID=translator.5023.1"
    );
    let form = format!(
        "fromLang=auto-detect&to=vi&text={}&token={}&key={}",
        percent_encode(text),
        percent_encode(&token),
        percent_encode(&key)
    );
    let resp = client
        .post(&url)
        .header("User-Agent", BROWSER_UA)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(form)
        .send()
        .map_err(|e| format!("Không gọi được Bing dịch: {}", e.without_url()))?;
    let status = resp.status();
    let body = resp
        .text()
        .map_err(|e| format!("Đọc phản hồi Bing lỗi: {}", e.without_url()))?;
    if !status.is_success() {
        return Err(format!(
            "Bing dịch trả HTTP {}: {}",
            status.as_u16(),
            truncate(&body, 160)
        ));
    }
    parse_bing(&body)
}

/// Trích (key, token, IG) từ HTML trang translator:
/// `params_AbusePreventionHelper = [key,"token",expiry]` và `IG:"..."`.
fn parse_bing_page(html: &str) -> Result<(String, String, String), String> {
    let marker = "params_AbusePreventionHelper";
    let start = html
        .find(marker)
        .ok_or_else(|| "Không tìm thấy token Bing trong trang translator".to_string())?;
    let rest = &html[start..];
    let open = rest
        .find('[')
        .ok_or_else(|| "Token Bing sai định dạng".to_string())?;
    let close = rest
        .find(']')
        .ok_or_else(|| "Token Bing sai định dạng".to_string())?;
    let inner = &rest[open + 1..close];
    let mut parts = inner.splitn(3, ',');
    let key = parts
        .next()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Token Bing thiếu key".to_string())?;
    let token = parts
        .next()
        .map(|s| s.trim().trim_matches('"').to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Token Bing thiếu token".to_string())?;
    let ig_marker = "IG:\"";
    let ig_start = html
        .find(ig_marker)
        .ok_or_else(|| "Không tìm thấy IG của Bing".to_string())?
        + ig_marker.len();
    let ig_end = html[ig_start..]
        .find('"')
        .ok_or_else(|| "IG của Bing sai định dạng".to_string())?
        + ig_start;
    Ok((key, token, html[ig_start..ig_end].to_string()))
}

/// Phản hồi dạng `[{"translations":[{"text":"...","to":"vi"}],...}]`.
fn parse_bing(body: &str) -> Result<String, String> {
    let v: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("Phản hồi Bing không phải JSON: {e}"))?;
    let text = v
        .get(0)
        .and_then(|x| x.get("translations"))
        .and_then(|x| x.get(0))
        .and_then(|x| x.get("text"))
        .and_then(|x| x.as_str())
        .ok_or_else(|| format!("Bing không trả bản dịch: {}", truncate(body, 160)))?;
    if text.trim().is_empty() {
        return Err("Bing trả bản dịch rỗng".to_string());
    }
    Ok(text.to_string())
}

// -------------------------------------------------------------------- AI

fn translate_ai(cfg: &TranslateConfig, text: &str) -> Result<String, String> {
    let url = cfg.ai_url.trim();
    let model = cfg.ai_model.trim();
    if url.is_empty() || model.is_empty() {
        return Err(
            "Chưa cấu hình endpoint AI — điền URL + model trong Cấu hình (mục Dịch thông báo lỗi)"
                .to_string(),
        );
    }
    const SYSTEM: &str = "Bạn là máy dịch. Dịch thông báo lỗi sau sang tiếng Việt. Chỉ trả bản dịch, giữ nguyên mã lỗi, request id và tên kỹ thuật.";
    let responses = cfg.ai_protocol == "responses";
    let payload = if responses {
        serde_json::json!({
            "model": model,
            "temperature": 0,
            "instructions": SYSTEM,
            "input": text
        })
    } else {
        serde_json::json!({
            "model": model,
            "temperature": 0,
            "messages": [
                { "role": "system", "content": SYSTEM },
                { "role": "user", "content": text }
            ]
        })
    };
    let mut req = http_client()?
        .post(url)
        .header("Content-Type", "application/json")
        .json(&payload);
    if !cfg.ai_key.trim().is_empty() {
        req = req.header("Authorization", format!("Bearer {}", cfg.ai_key.trim()));
    }
    let resp = req
        .send()
        .map_err(|e| format!("Không gọi được endpoint AI: {}", e.without_url()))?;
    let status = resp.status();
    let body = resp
        .text()
        .map_err(|e| format!("Đọc phản hồi AI lỗi: {}", e.without_url()))?;
    if !status.is_success() {
        return Err(format!(
            "Endpoint AI trả HTTP {}: {}",
            status.as_u16(),
            truncate(&body, 200)
        ));
    }
    if responses {
        parse_ai_responses(&body)
    } else {
        parse_ai(&body)
    }
}

/// Phản hồi Responses API: `output[].content[].text` (type output_text),
/// hoặc `output_text` ở cấp trên cùng nếu server có trả sẵn.
fn parse_ai_responses(body: &str) -> Result<String, String> {
    let v: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("Phản hồi AI không phải JSON: {e}"))?;
    if let Some(t) = v.get("output_text").and_then(|x| x.as_str()) {
        if !t.trim().is_empty() {
            return Ok(t.trim().to_string());
        }
    }
    let mut out = String::new();
    if let Some(items) = v.get("output").and_then(|x| x.as_array()) {
        for item in items {
            if let Some(parts) = item.get("content").and_then(|x| x.as_array()) {
                for part in parts {
                    if part.get("type").and_then(|x| x.as_str()) == Some("output_text") {
                        if let Some(t) = part.get("text").and_then(|x| x.as_str()) {
                            out.push_str(t);
                        }
                    }
                }
            }
        }
    }
    let out = out.trim().to_string();
    if out.is_empty() {
        return Err(format!(
            "Endpoint AI (Responses) không trả nội dung dịch: {}",
            truncate(body, 200)
        ));
    }
    Ok(out)
}

/// Phản hồi OpenAI-compatible: `choices[0].message.content`.
fn parse_ai(body: &str) -> Result<String, String> {
    let v: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("Phản hồi AI không phải JSON: {e}"))?;
    let content = v
        .get("choices")
        .and_then(|x| x.get(0))
        .and_then(|x| x.get("message"))
        .and_then(|x| x.get("content"))
        .and_then(|x| x.as_str())
        .ok_or_else(|| format!("Endpoint AI không trả nội dung dịch: {}", truncate(body, 200)))?;
    let out = content.trim().to_string();
    if out.is_empty() {
        return Err("Endpoint AI trả bản dịch rỗng".to_string());
    }
    Ok(out)
}

// ----------------------------------------------------------------- chung

fn truncate(s: &str, max_chars: usize) -> String {
    let mut out: String = s.chars().take(max_chars).collect();
    if s.chars().count() > max_chars {
        out.push('…');
    }
    out
}

/// Percent-encode theo RFC 3986 (ký tự không bảo lưu giữ nguyên).
fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_encode_cjk_and_space() {
        assert_eq!(percent_encode("a b"), "a%20b");
        assert_eq!(percent_encode("上"), "%E4%B8%8A");
        assert_eq!(percent_encode("id: abc-1_2.~"), "id%3A%20abc-1_2.~");
    }

    #[test]
    fn parse_google_joins_segments() {
        let body = r#"[[["Dịch vụ ","上游",null,null,3],["không khả dụng","不可用",null,null,3]],null,"zh-CN"]"#;
        assert_eq!(parse_google(body).unwrap(), "Dịch vụ không khả dụng");
        assert!(parse_google("[]").is_err());
        assert!(parse_google("not json").is_err());
    }

    #[test]
    fn parse_bing_page_extracts_token() {
        let html = r#"... IG:"ABC123DEF" ... params_AbusePreventionHelper = [123456,"tok_abc-XYZ",3600000]; ..."#;
        let (key, token, ig) = parse_bing_page(html).unwrap();
        assert_eq!(key, "123456");
        assert_eq!(token, "tok_abc-XYZ");
        assert_eq!(ig, "ABC123DEF");
        assert!(parse_bing_page("<html></html>").is_err());
    }

    #[test]
    fn parse_bing_and_ai() {
        let bing = r#"[{"translations":[{"text":"Dịch vụ không khả dụng","to":"vi"}],"detectedLanguage":{"language":"zh-Hans"}}]"#;
        assert_eq!(parse_bing(bing).unwrap(), "Dịch vụ không khả dụng");
        assert!(parse_bing("{}").is_err());
        let ai = r#"{"choices":[{"message":{"content":"  Bản dịch AI  "}}]}"#;
        assert_eq!(parse_ai(ai).unwrap(), "Bản dịch AI");
        assert!(parse_ai("{}").is_err());
        let resp = r#"{"output":[{"type":"reasoning","content":[]},{"type":"message","content":[{"type":"output_text","text":" Bản dịch Responses "}]}]}"#;
        assert_eq!(parse_ai_responses(resp).unwrap(), "Bản dịch Responses");
        let resp2 = r#"{"output_text":"Bản dịch sẵn","output":[]}"#;
        assert_eq!(parse_ai_responses(resp2).unwrap(), "Bản dịch sẵn");
        assert!(parse_ai_responses("{}").is_err());
    }
}
