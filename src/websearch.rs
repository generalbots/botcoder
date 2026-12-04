//! Web search and page fetch tools with a configurable endpoint.
//!
//! No vendor is hardcoded: the endpoint contract is described in the issue and
//! exercised by tests. Private addresses are refused for page fetches.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct WebSearchConfig {
    pub endpoint: String,
    pub api_key: String,
    pub method: String,
    pub query_param: String,
    pub limit_param: String,
    pub headers: Vec<(String, String)>,
    pub result_path: String,
    pub title_field: String,
    pub url_field: String,
    pub snippet_field: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SearchResult {
    pub title: String,
    pub url: String,
    pub snippet: String,
}

impl WebSearchConfig {
    pub fn from_config(raw: &Value) -> Option<Self> {
        let section = raw.get("websearch")?;
        let endpoint = section.get("endpoint")?.as_str()?.trim().to_string();
        if endpoint.is_empty() {
            return None;
        }
        let headers = section
            .get("headers")
            .and_then(|value| value.as_object())
            .map(|map| {
                map.iter()
                    .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_string())))
                    .collect()
            })
            .unwrap_or_default();

        Some(Self {
            endpoint: crate::config::expand_env(&endpoint),
            api_key: section
                .get("api_key")
                .and_then(|value| value.as_str())
                .map(crate::config::expand_env)
                .unwrap_or_default(),
            method: section
                .get("method")
                .and_then(|value| value.as_str())
                .unwrap_or("GET")
                .to_ascii_uppercase(),
            query_param: section
                .get("query_param")
                .and_then(|value| value.as_str())
                .unwrap_or("q")
                .to_string(),
            limit_param: section
                .get("limit_param")
                .and_then(|value| value.as_str())
                .unwrap_or("limit")
                .to_string(),
            headers,
            result_path: section
                .get("result_path")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string(),
            title_field: section
                .get("title_field")
                .and_then(|value| value.as_str())
                .unwrap_or("title")
                .to_string(),
            url_field: section
                .get("url_field")
                .and_then(|value| value.as_str())
                .unwrap_or("url")
                .to_string(),
            snippet_field: section
                .get("snippet_field")
                .and_then(|value| value.as_str())
                .unwrap_or("snippet")
                .to_string(),
        })
    }
}

pub struct WebSearchClient {
    config: WebSearchConfig,
    client: reqwest::Client,
    cache: Mutex<HashMap<String, (Instant, Vec<SearchResult>)>>,
    page_cache: Mutex<HashMap<String, (Instant, String)>>,
}

impl WebSearchClient {
    pub fn new(config: WebSearchConfig) -> Self {
        Self {
            config,
            client: reqwest::Client::new(),
            cache: Mutex::new(HashMap::new()),
            page_cache: Mutex::new(HashMap::new()),
        }
    }

    pub async fn search(
        &self,
        query: &str,
        max_results: usize,
    ) -> Result<Vec<SearchResult>, String> {
        let query = query.trim();
        if query.is_empty() {
            return Err("query is empty".to_string());
        }
        if query.chars().count() > 500 {
            return Err("query is longer than 500 characters".to_string());
        }
        let limit = max_results.clamp(1, 10);
        let key = format!("{query}|{limit}");

        if let Ok(cache) = self.cache.lock() {
            if let Some((stamp, results)) = cache.get(&key) {
                if stamp.elapsed() < Duration::from_secs(600) {
                    return Ok(results.clone());
                }
            }
        }

        let mut request = if self.config.method == "POST" {
            self.client
                .post(&self.config.endpoint)
                .json(&serde_json::json!({
                    self.config.query_param.clone(): query,
                    self.config.limit_param.clone(): limit,
                }))
        } else {
            self.client.get(&self.config.endpoint).query(&[
                (self.config.query_param.as_str(), query),
                (self.config.limit_param.as_str(), &limit.to_string()),
            ])
        };

        if !self.config.api_key.is_empty() {
            request = request.bearer_auth(&self.config.api_key);
        }
        for (name, value) in &self.config.headers {
            request = request.header(name, value);
        }

        let response = request
            .send()
            .await
            .map_err(|error| format!("search request failed: {error}"))?;
        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|error| format!("search response failed: {error}"))?;
        if !status.is_success() {
            return Err(format!("search endpoint returned {status}"));
        }

        let value: Value =
            serde_json::from_str(&text).map_err(|error| format!("invalid search JSON: {error}"))?;
        let results = parse_results(&value, &self.config, limit)?;

        if let Ok(mut cache) = self.cache.lock() {
            if cache.len() > 200 {
                cache.clear();
            }
            cache.insert(key, (Instant::now(), results.clone()));
        }
        Ok(results)
    }

    pub async fn fetch_url(&self, url: &str) -> Result<String, String> {
        let url = url.trim();
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return Err("only http and https URLs are allowed".to_string());
        }
        if is_private_url(url) {
            return Err("refusing to fetch a private or loopback address".to_string());
        }

        if let Ok(cache) = self.page_cache.lock() {
            if let Some((stamp, page)) = cache.get(url) {
                if stamp.elapsed() < Duration::from_secs(300) {
                    return Ok(page.clone());
                }
            }
        }

        let response = self
            .client
            .get(url)
            .header("user-agent", "vibe/0.3")
            .send()
            .await
            .map_err(|error| format!("fetch failed: {error}"))?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("fetch returned {status}"));
        }
        let bytes = response
            .bytes()
            .await
            .map_err(|error| format!("cannot read body: {error}"))?;
        let capped = &bytes[..bytes.len().min(2 * 1024 * 1024)];
        let text = String::from_utf8_lossy(capped);
        let page = cap_chars(&strip_html(&text), 20_000);

        if let Ok(mut cache) = self.page_cache.lock() {
            if cache.len() > 100 {
                cache.clear();
            }
            cache.insert(url.to_string(), (Instant::now(), page.clone()));
        }
        Ok(page)
    }
}

pub fn parse_results(
    value: &Value,
    config: &WebSearchConfig,
    limit: usize,
) -> Result<Vec<SearchResult>, String> {
    let mut node = value;
    if !config.result_path.is_empty() {
        for part in config.result_path.split('.') {
            node = node
                .get(part)
                .ok_or_else(|| format!("result_path `{}` not found", config.result_path))?;
        }
    }

    let items = node
        .as_array()
        .ok_or_else(|| "search results are not an array".to_string())?;

    Ok(items
        .iter()
        .take(limit)
        .filter_map(|item| {
            Some(SearchResult {
                title: item.get(&config.title_field)?.as_str()?.to_string(),
                url: item.get(&config.url_field)?.as_str()?.to_string(),
                snippet: item.get(&config.snippet_field)?.as_str()?.to_string(),
            })
        })
        .collect())
}

pub fn is_private_url(url: &str) -> bool {
    let after_scheme = url.split("://").nth(1).unwrap_or("");
    let authority = after_scheme.split('/').next().unwrap_or("");
    let host = authority
        .rsplit('@')
        .next()
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("");

    if host.is_empty() {
        return true;
    }
    if host.eq_ignore_ascii_case("localhost") || host == "::1" {
        return true;
    }
    if host.starts_with("127.") || host.starts_with("10.") || host.starts_with("192.168.") {
        return true;
    }
    if host.starts_with("169.254.") {
        return true;
    }
    if let Some(rest) = host.strip_prefix("172.") {
        if let Some(second) = rest.split('.').next() {
            if let Ok(octet) = second.parse::<u8>() {
                if (16..=31).contains(&octet) {
                    return true;
                }
            }
        }
    }
    false
}

pub fn strip_html(html: &str) -> String {
    let mut output = String::with_capacity(html.len());
    let lower = html.to_ascii_lowercase();
    let mut index = 0usize;
    let bytes = html.as_bytes();

    while index < bytes.len() {
        if lower[index..].starts_with("<script") || lower[index..].starts_with("<style") {
            let tag = if lower[index..].starts_with("<script") {
                "</script>"
            } else {
                "</style>"
            };
            if let Some(end) = lower[index..].find(tag) {
                index += end + tag.len();
                continue;
            }
            break;
        }
        if bytes[index] == b'<' {
            if let Some(end) = lower[index..].find('>') {
                index += end + 1;
                output.push(' ');
                continue;
            }
        }
        output.push(html[index..].chars().next().unwrap_or(' '));
        index += html[index..]
            .chars()
            .next()
            .map(char::len_utf8)
            .unwrap_or(1);
    }

    output
}

fn cap_chars(text: &str, limit: usize) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= limit {
        collapsed
    } else {
        collapsed.chars().take(limit).collect::<String>() + "…"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> WebSearchConfig {
        WebSearchConfig {
            endpoint: "https://example.test".to_string(),
            api_key: String::new(),
            method: "GET".to_string(),
            query_param: "q".to_string(),
            limit_param: "limit".to_string(),
            headers: Vec::new(),
            result_path: "results".to_string(),
            title_field: "title".to_string(),
            url_field: "url".to_string(),
            snippet_field: "snippet".to_string(),
        }
    }

    #[test]
    fn parses_result_path() {
        let value = serde_json::json!({
            "results": [
                {"title": "A", "url": "https://a", "snippet": "sa"},
                {"title": "B", "url": "https://b", "snippet": "sb"}
            ]
        });
        let results = parse_results(&value, &config(), 5).unwrap();
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].title, "A");
    }

    #[test]
    fn clamps_limits() {
        let value = serde_json::json!({"results": [
            {"title":"A","url":"u","snippet":"s"},
            {"title":"B","url":"u","snippet":"s"}
        ]});
        assert_eq!(parse_results(&value, &config(), 1).unwrap().len(), 1);
    }

    #[test]
    fn rejects_private_hosts() {
        assert!(is_private_url("http://127.0.0.1/x"));
        assert!(is_private_url("http://localhost:3000"));
        assert!(is_private_url("http://10.0.0.5"));
        assert!(is_private_url("http://172.20.1.1"));
        assert!(!is_private_url("https://example.com/x"));
    }

    #[test]
    fn strips_script_and_style() {
        let html = "<html><style>x{}</style><script>bad()</script><p>Hello</p></html>";
        let text = strip_html(html);
        assert!(text.contains("Hello"));
        assert!(!text.contains("bad"));
        assert!(!text.contains("x{}"));
    }

    #[test]
    fn missing_endpoint_disables_client() {
        assert!(WebSearchConfig::from_config(&serde_json::json!({"websearch": {}})).is_none());
    }

    #[test]
    fn cap_truncates() {
        let text = "a".repeat(50);
        assert!(cap_chars(&text, 10).ends_with('…'));
    }
}
