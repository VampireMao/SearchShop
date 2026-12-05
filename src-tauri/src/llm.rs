use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use keyring::Entry;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::db::{self, Db};
use crate::models::{ProductSeed, SearchSpec};

const DEFAULT_PROVIDER: &str = "deepseek";
const DEFAULT_BASE_URL: &str = "https://api.deepseek.com/v1";
const DEFAULT_MODEL: &str = "deepseek-chat";
const DEFAULT_TEMPERATURE: f64 = 0.2;
const KEYRING_SERVICE: &str = "SearchShop";
const KEYRING_USER: &str = "llm_api_key";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmSettings {
    pub provider: String,
    pub base_url: String,
    pub model: String,
    pub temperature: f64,
    pub api_key_set: bool,
    pub configured: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmSettingsInput {
    pub provider: String,
    pub base_url: String,
    pub model: String,
    pub temperature: Option<f64>,
    pub api_key: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmTestResult {
    pub ok: bool,
    pub latency_ms: u64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RankedProduct {
    pub id: String,
    pub score: f64,
    pub reason: String,
}

struct ResolvedConfig {
    base_url: String,
    model: String,
    temperature: f64,
    api_key: Option<String>,
}

pub fn is_configured(settings: &LlmSettings) -> bool {
    settings.configured
        && !settings.base_url.trim().is_empty()
        && !settings.model.trim().is_empty()
}

fn validate_base_url(base_url: &str) -> Result<()> {
    let parsed = reqwest::Url::parse(base_url)
        .map_err(|error| anyhow!("Base URL 格式无效：{error}"))?;

    match parsed.scheme() {
        "https" => Ok(()),
        "http" => {
            let host = parsed.host_str().unwrap_or("");
            if host == "127.0.0.1" || host == "localhost" || host == "::1" {
                Ok(())
            } else {
                Err(anyhow!(
                    "远程模型地址必须使用 https；只有本机地址可以使用 http"
                ))
            }
        }
        scheme => Err(anyhow!("不支持的协议：{scheme}，请使用 https")),
    }
}

fn stored_api_key() -> Option<String> {
    Entry::new(KEYRING_SERVICE, KEYRING_USER)
        .ok()?
        .get_password()
        .ok()
}

pub async fn load_settings(db: &Db) -> Result<LlmSettings> {
    let provider = db::get_setting(db, "llm_provider")
        .await?
        .unwrap_or_else(|| DEFAULT_PROVIDER.to_string());
    let saved_base_url = db::get_setting(db, "llm_base_url").await?;
    let saved_model = db::get_setting(db, "llm_model").await?;
    let configured = saved_base_url.is_some() && saved_model.is_some();
    let base_url = saved_base_url.unwrap_or_else(|| DEFAULT_BASE_URL.to_string());
    let model = saved_model.unwrap_or_else(|| DEFAULT_MODEL.to_string());
    let temperature = db::get_setting(db, "llm_temperature")
        .await?
        .and_then(|value| value.parse::<f64>().ok())
        .unwrap_or(DEFAULT_TEMPERATURE)
        .clamp(0.0, 2.0);

    Ok(LlmSettings {
        provider,
        base_url,
        model,
        temperature,
        api_key_set: stored_api_key().is_some(),
        configured,
    })
}

pub async fn save_settings(db: &Db, input: LlmSettingsInput) -> Result<LlmSettings> {
    let base_url = input
        .base_url
        .trim()
        .trim_end_matches('/')
        .to_string();
    validate_base_url(&base_url)?;

    let model = input.model.trim().to_string();
    if model.is_empty() {
        return Err(anyhow!("模型名称不能为空"));
    }

    let provider = if input.provider.trim().is_empty() {
        "custom".to_string()
    } else {
        input.provider.trim().to_string()
    };
    let temperature = input
        .temperature
        .unwrap_or(DEFAULT_TEMPERATURE)
        .clamp(0.0, 2.0);

    if let Some(api_key) = input
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let entry = Entry::new(KEYRING_SERVICE, KEYRING_USER)
            .map_err(|error| anyhow!("无法访问 Windows 凭据管理器：{error}"))?;
        entry
            .set_password(api_key)
            .map_err(|error| anyhow!("保存 API Key 失败：{error}"))?;
    }

    db::set_setting(db, "llm_provider", &provider).await?;
    db::set_setting(db, "llm_base_url", &base_url).await?;
    db::set_setting(db, "llm_model", &model).await?;
    db::set_setting(db, "llm_temperature", &temperature.to_string()).await?;

    load_settings(db).await
}

pub async fn test_connection(db: &Db, input: LlmSettingsInput) -> Result<LlmTestResult> {
    let stored = load_settings(db).await?;

    let base_url = if input.base_url.trim().is_empty() {
        stored.base_url.clone()
    } else {
        input.base_url.trim().trim_end_matches('/').to_string()
    };
    let model = if input.model.trim().is_empty() {
        stored.model.clone()
    } else {
        input.model.trim().to_string()
    };
    if base_url.is_empty() || model.is_empty() {
        return Err(anyhow!("请先填写 Base URL 和模型名称"));
    }

    let temperature = input
        .temperature
        .unwrap_or(stored.temperature)
        .clamp(0.0, 2.0);
    let api_key = input
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.to_string())
        .or_else(stored_api_key);

    let config = ResolvedConfig {
        base_url,
        model,
        temperature,
        api_key,
    };
    let started = Instant::now();
    let content = chat(
        &config,
        vec![
            json!({"role": "system", "content": "你是连接测试助手。"}),
            json!({"role": "user", "content": "只回复 OK"}),
        ],
        16,
    )
    .await?;
    let latency_ms = started.elapsed().as_millis() as u64;

    let message = if content.is_empty() {
        format!("连接成功（{latency_ms} ms），模型未返回文本")
    } else {
        format!("{}（{latency_ms} ms）", truncate(&content, 80))
    };

    Ok(LlmTestResult {
        ok: true,
        latency_ms,
        message,
    })
}

pub async fn rank_products(
    db: &Db,
    query: &str,
    spec: &SearchSpec,
    candidates: &[ProductSeed],
) -> Result<Vec<RankedProduct>> {
    let settings = load_settings(db).await?;
    if !is_configured(&settings) {
        return Err(anyhow!("未配置模型"));
    }

    let config = ResolvedConfig {
        base_url: settings.base_url,
        model: settings.model,
        temperature: settings.temperature,
        api_key: stored_api_key(),
    };

    let mut all_scores = Vec::new();

    for batch in candidates.chunks(20) {
        if batch.is_empty() {
            continue;
        }

        let items = batch
            .iter()
            .map(|product| {
                json!({
                    "id": product.site_item_id,
                    "title": product.title,
                    "price": product.price,
                    "sales": product.sales,
                    "rating": product.rating,
                    "shop": product.shop_name,
                })
            })
            .collect::<Vec<_>>();

        let sort_hint = match spec.sort.as_str() {
            "price_asc" => "用户明确要求最便宜/低价，请优先价格低的商品。",
            "sales_desc" => "用户明确按销量排序，请优先销量高的商品。",
            "rating_desc" => "用户明确按评分排序，请优先评分高的商品。",
            _ => "请按相关性、性价比、销量和风险综合排序。",
        };
        let payload = json!({
            "query": query,
            "sort": &spec.sort,
            "filters": {
                "priceMax": spec.price_max,
                "minRating": spec.min_rating,
            },
            "items": items,
        });

        let messages = vec![
            json!({
                "role": "system",
                "content": "你是电商搜索排序助手。只输出 JSON，不要输出 Markdown、解释或代码块。"
            }),
            json!({
                "role": "user",
                "content": format!(
                    "{sort_hint}给每个商品 0-100 分和不超过 30 字的中文理由。必须使用给定 id，不要编造商品。输出格式：{{\"items\":[{{\"id\":\"...\",\"score\":88,\"reason\":\"...\"}}]}}\n候选：{payload}"
                )
            }),
        ];

        let content = chat(&config, messages, 2500).await?;
        let scores = parse_rank_response(&content)?;

        for score in scores {
            if batch
                .iter()
                .any(|product| product.site_item_id == score.id)
            {
                all_scores.push(score);
            }
        }
    }

    if all_scores.is_empty() {
        return Err(anyhow!("模型没有返回有效排序结果"));
    }

    Ok(all_scores)
}

async fn chat(config: &ResolvedConfig, messages: Vec<Value>, max_tokens: u32) -> Result<String> {
    validate_base_url(&config.base_url)?;
    let url = endpoint(&config.base_url);
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .build()?;

    let body = json!({
        "model": config.model,
        "messages": messages,
        "temperature": config.temperature,
        "stream": false,
        "max_tokens": max_tokens,
    });

    let mut request = client.post(&url).json(&body);
    if let Some(api_key) = config
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        request = request.header("Authorization", format!("Bearer {api_key}"));
    }

    let response = request.send().await?;
    let status = response.status();
    let body = response.text().await?;

    if !status.is_success() {
        return Err(anyhow!(
            "模型接口返回 HTTP {}：{}",
            status.as_u16(),
            truncate(&body, 300)
        ));
    }

    let parsed: ChatResponse = serde_json::from_str(&body)
        .map_err(|error| anyhow!("无法解析模型响应：{error}；原始内容：{}", truncate(&body, 300)))?;

    let content = parsed
        .choices
        .first()
        .and_then(|choice| {
            choice
                .message
                .content
                .clone()
                .or_else(|| choice.message.reasoning_content.clone())
        })
        .unwrap_or_default();

    Ok(content.trim().to_string())
}

fn endpoint(base_url: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    if base.ends_with("/chat/completions") {
        base.to_string()
    } else {
        format!("{base}/chat/completions")
    }
}

fn parse_rank_response(content: &str) -> Result<Vec<RankedProduct>> {
    let json = extract_json(content);

    let items = if let Ok(response) = serde_json::from_str::<RankResponse>(json) {
        response.items
    } else {
        serde_json::from_str::<Vec<RankItem>>(json).map_err(|error| {
            anyhow!(
                "模型返回的排序 JSON 无法解析：{error}；原始内容：{}",
                truncate(content, 300)
            )
        })?
    };

    Ok(items
        .into_iter()
        .filter(|item| !item.id.trim().is_empty())
        .map(|item| RankedProduct {
            id: item.id,
            score: item.score.clamp(0.0, 100.0),
            reason: truncate(&item.reason, 120),
        })
        .collect())
}

fn extract_json(content: &str) -> &str {
    let mut text = content.trim();
    if let Some(rest) = text.strip_prefix("```json") {
        text = rest;
    } else if let Some(rest) = text.strip_prefix("```") {
        text = rest;
    }
    if let Some(rest) = text.strip_suffix("```") {
        text = rest;
    }
    let text = text.trim();

    if let (Some(start), Some(end)) = (text.find('{'), text.rfind('}')) {
        &text[start..=end]
    } else if let (Some(start), Some(end)) = (text.find('['), text.rfind(']')) {
        &text[start..=end]
    } else {
        text
    }
}

fn truncate(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

#[derive(Deserialize)]
struct RankResponse {
    items: Vec<RankItem>,
}

#[derive(Deserialize)]
struct RankItem {
    id: String,
    #[serde(default)]
    score: f64,
    #[serde(default)]
    reason: String,
}

#[derive(Deserialize)]
struct ChatResponse {
    choices: Vec<ChatChoice>,
}

#[derive(Deserialize)]
struct ChatChoice {
    message: ChatMessage,
}

#[derive(Deserialize)]
struct ChatMessage {
    content: Option<String>,
    #[serde(default)]
    reasoning_content: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::validate_base_url;

    #[test]
    fn allows_loopback_http() {
        assert!(validate_base_url("http://127.0.0.1:11434/v1").is_ok());
        assert!(validate_base_url("http://localhost:11434/v1").is_ok());
    }

    #[test]
    fn allows_remote_https() {
        assert!(validate_base_url("https://api.example.com/v1").is_ok());
    }

    #[test]
    fn rejects_remote_http() {
        assert!(validate_base_url("http://api.example.com/v1").is_err());
    }
}
