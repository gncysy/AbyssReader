use crate::error::Result;
use crate::network::http::{execute_http_request_full, HttpResponse};
use std::collections::HashMap;

const DEFAULT_TIMEOUT_SECS: u64 = 30;

#[tauri::command]
pub async fn fetch_url(
    url: String,
    method: Option<String>,
    body: Option<String>,
    headers: Option<HashMap<String, String>>,
    charset: Option<String>,
    use_webview: Option<bool>,
    web_js: Option<String>,
    timeout_secs: Option<u64>,
    source_type: Option<i32>,
    preserve_style: Option<bool>,
    _body_js: Option<String>,
) -> Result<HttpResponse> {
    let method_str = method.unwrap_or_else(|| "GET".into());
    let timeout = timeout_secs.unwrap_or(DEFAULT_TIMEOUT_SECS);

    if use_webview == Some(true) {
        let app = crate::js_runtime::ops::get_app_handle()
            .ok_or_else(|| crate::error::AbyssError::WebViewError("AppHandle 未初始化".into()))?;
        // WebView 路径返回结构化结果（status 恒为 200，因为 WebView 加载后取 body）
        let body = crate::commands::webview::fetch_webview(
            app,
            url.clone(),
            Some(method_str),
            body,
            headers,
            charset,
            Some(true),
            web_js,
            Some(timeout),
            source_type,
            preserve_style,
        )
        .await?;
        return Ok(HttpResponse {
            status: 200,
            body,
            headers: HashMap::new(),
            url,
        });
    }

    execute_http_request_full(&url, &method_str, headers, body, charset, timeout).await
}

#[tauri::command]
pub async fn download_binary(
    url: String,
    headers: Option<HashMap<String, String>>,
) -> Result<String> {
    use base64::Engine;
    use reqwest::Client;

    let client = Client::builder()
        .user_agent(crate::utils::DEFAULT_UA)
        .danger_accept_invalid_certs(true)
        .timeout(std::time::Duration::from_secs(DEFAULT_TIMEOUT_SECS))
        .build()
        .map_err(|e| crate::error::AbyssError::NetworkError(e.to_string()))?;

    let mut req = client.get(&url);
    if let Some(h) = headers {
        for (k, v) in h {
            req = req.header(k, v);
        }
    }

    let response = req
        .send()
        .await
        .map_err(|e| crate::error::AbyssError::NetworkError(e.to_string()))?;

    let bytes = response
        .bytes()
        .await
        .map_err(|e| crate::error::AbyssError::NetworkError(e.to_string()))?;

    Ok(base64::engine::general_purpose::STANDARD.encode(&bytes))
}

/// 解析 URL 的 `,{...}` 尾缀为 headers + 其他选项。
/// 对齐 Legado：封面 URL 可能形如 `https://img/1.jpg,{"headers":{"Referer":"..."}}`
fn parse_url_options(raw: &str) -> (String, Option<HashMap<String, String>>) {
    let comma_brace = raw.rfind(",{");
    let Some(pos) = comma_brace else {
        return (raw.trim().to_string(), None);
    };
    let url = raw[..pos].trim().to_string();
    let option_str = &raw[pos + 1..];
    // 尝试直接解析；失败时尝试补 key 的引号（容忍 {headers:{...}} 这种非标准 JSON）
    let parsed = serde_json::from_str::<serde_json::Value>(option_str).ok().or_else(|| {
        let fixed = option_str
            .replace("{headers:", "{\"headers\":")
            .replace(",headers:", ",\"headers\":")
            .replace("{method:", "{\"method\":")
            .replace(",method:", ",\"method\":");
        serde_json::from_str::<serde_json::Value>(&fixed).ok()
    });
    let headers = parsed.as_ref()
        .and_then(|v| v.get("headers"))
        .and_then(|h| serde_json::from_value::<HashMap<String, String>>(h.clone()).ok());
    (url, headers)
}

#[tauri::command]
pub async fn proxy_image(url: String, source_json: String) -> Result<String> {
    use base64::Engine;
    use reqwest::Client;
    use crate::storage::cache::{self, CacheCategory};
    use crate::utils::detect_image_type;
    use crate::network::headers::build_headers;

    let source: serde_json::Value = serde_json::from_str(&source_json)
        .map_err(|e| crate::error::AbyssError::ParseError(e.to_string()))?;

    // 对齐 Legado：解析 URL 的 ,{...} 尾缀作为额外 headers
    let (clean_url, url_headers) = parse_url_options(&url);

    let cache_key = crate::utils::md5_hex(clean_url.as_bytes());

    if let Some(data) = cache::cache_get(CacheCategory::Image, &cache_key) {
        let ct = detect_image_type(&data);
        return Ok(format!(
            "data:{};base64,{}",
            ct,
            base64::engine::general_purpose::STANDARD.encode(&data)
        ));
    }

    let client = Client::builder()
        .danger_accept_invalid_certs(true)
        .timeout(std::time::Duration::from_secs(DEFAULT_TIMEOUT_SECS))
        .build()
        .map_err(|e| crate::error::AbyssError::NetworkError(e.to_string()))?;

    let mut req = client.get(&clean_url);

    // 基础 headers（UA / Referer / Cookie 等，来自书源）
    let headers = build_headers(&source, false);
    for (k, v) in &headers {
        req = req.header(k.as_str(), v.as_str());
    }
    // 叠加 URL 尾缀里的 headers（优先覆盖）
    if let Some(h) = &url_headers {
        for (k, v) in h {
            req = req.header(k.as_str(), v.as_str());
        }
    }

    let response = req
        .send()
        .await
        .map_err(|e| crate::error::AbyssError::NetworkError(e.to_string()))?;

    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("image/webp")
        .to_string();

    let bytes = response
        .bytes()
        .await
        .map_err(|e| crate::error::AbyssError::NetworkError(e.to_string()))?;

    cache::cache_put(CacheCategory::Image, &cache_key, &bytes)?;

    Ok(format!(
        "data:{};base64,{}",
        content_type,
        base64::engine::general_purpose::STANDARD.encode(&bytes)
    ))
}
