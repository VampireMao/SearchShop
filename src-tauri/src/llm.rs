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
    pub keep: bool,
    pub score: f64,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct ParsedQuery {
    pub keywords: String,
    pub price_min: Option<f64>,
    pub price_max: Option<f64>,
    pub min_rating: Option<f64>,
    pub sort: String,
    pub exclude: Vec<String>,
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

pub async fn parse_search_spec(db: &Db, query: &str) -> Result<ParsedQuery> {
    let settings = load_settings(db).await?;
    if !is_configured(&settings) {
        return Err(anyhow!("未配置模型"));
    }

    let config = ResolvedConfig {
        base_url: settings.base_url,
        model: settings.model,
        temperature: 0.0,
        api_key: stored_api_key(),
    };

    let prompt = format!(
        "把用户的购物需求解析为淘宝搜索参数。只输出 JSON，格式：\
{{\"keywords\":\"...\",\"priceMin\":null,\"priceMax\":null,\"minRating\":null,\"sort\":\"relevance\",\"exclude\":[]}}\n\
规则：\n\
1. keywords 只保留用于搜索的商品名称、品类、品牌、型号，去掉“我想要/帮我找/推荐”等口语，以及价格、评分、排序等条件。\n\
2. priceMin/priceMax 为数字（元），没有则 null。\n\
3. minRating 为 0-5 的数字，没有则 null。\n\
4. sort 只能是 relevance、price_asc、sales_desc、rating_desc。\n\
5. exclude 为需要排除的关键词数组，没有则 []。\n\
用户输入：{query}"
    );

    let messages = vec![
        json!({
            "role": "system",
            "content": "你是电商搜索需求解析助手。只输出 JSON，不要输出 Markdown、解释或代码块。"
        }),
        json!({"role": "user", "content": prompt}),
    ];

    let content = chat_with_timeout(
        &config,
        messages,
        300,
        Duration::from_secs(30),
    )
    .await?;
    parse_query_response(&content)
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
            "price_asc" => {
                "用户要求价格从低到高：在相关商品中价格越低分数越高；不相关商品必须 keep=false。"
            }
            "sales_desc" => {
                "用户要求销量优先：在相关商品中销量越高分数越高；不相关商品必须 keep=false。"
            }
            "rating_desc" => {
                "用户要求评分优先：在相关商品中评分越高分数越高；不相关商品必须 keep=false。"
            }
            _ => "请按相关性、性价比、销量和风险综合排序；不相关商品必须 keep=false。",
        };
        let payload = json!({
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
                    "用户原始需求：{query}\n搜索关键词：{keywords}\n{sort_hint}\n相关性是硬门槛：商品必须与搜索词中的型号、品类一致。例如搜索 ESP32-C5 时，ESP32-P4、ESP32-C3、ESP32-S3 都不相关，即使价格更低也必须 keep=false。\n淘宝搜索卡片价格可能只是最低 SKU（配件）价。若某商品价格显著低于同批同类商品（例如低于中位价的一半），理由中标注“可能为最低 SKU/配件价”，并降低分数；价格升序时也不要把它排在最前面。\n给每个商品输出 keep（是否相关）、0-100 分（仅用于相关商品之间排序）和不超过 30 字的中文理由。必须使用给定 id，不要编造商品。输出格式：{{\"items\":[{{\"id\":\"...\",\"keep\":true,\"score\":88,\"reason\":\"...\"}}]}}\n候选：{payload}",
                    keywords = spec.keywords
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
    chat_with_timeout(config, messages, max_tokens, Duration::from_secs(60)).await
}

async fn chat_with_timeout(
    config: &ResolvedConfig,
    messages: Vec<Value>,
    max_tokens: u32,
    timeout: Duration,
) -> Result<String> {
    validate_base_url(&config.base_url)?;
    let url = endpoint(&config.base_url);
    let client = reqwest::Client::builder().timeout(timeout).build()?;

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
            keep: item.keep,
            score: item.score.clamp(0.0, 100.0),
            reason: truncate(&item.reason, 120),
        })
        .collect())
}

fn parse_query_response(content: &str) -> Result<ParsedQuery> {
    let json = extract_json(content);
    let raw: ParsedQueryResponse = serde_json::from_str(json).map_err(|error| {
        anyhow!(
            "模型返回的解析 JSON 无法解析：{error}；原始内容：{}",
            truncate(content, 300)
        )
    })?;

    let keywords = raw.keywords.unwrap_or_default().trim().to_string();
    if keywords.is_empty() {
        return Err(anyhow!("模型没有返回有效的搜索关键词"));
    }

    let mut price_min = sanitize_price(raw.price_min);
    let mut price_max = sanitize_price(raw.price_max);
    if let (Some(min), Some(max)) = (price_min, price_max) {
        if min > max {
            std::mem::swap(&mut price_min, &mut price_max);
        }
    }

    let min_rating = raw
        .min_rating
        .filter(|value| value.is_finite() && *value > 0.0 && *value <= 5.0);

    let sort = match raw.sort.as_deref().unwrap_or("relevance") {
        "price_asc" => "price_asc",
        "sales_desc" => "sales_desc",
        "rating_desc" => "rating_desc",
        _ => "relevance",
    }
    .to_string();

    let mut exclude = Vec::new();
    for item in raw.exclude.unwrap_or_default() {
        let item = item.trim();
        if !item.is_empty() && !exclude.iter().any(|existing| existing == item) {
            exclude.push(truncate(item, 30));
        }
        if exclude.len() >= 20 {
            break;
        }
    }

    Ok(ParsedQuery {
        keywords: truncate(&keywords, 100),
        price_min,
        price_max,
        min_rating,
        sort,
        exclude,
    })
}

fn sanitize_price(value: Option<f64>) -> Option<f64> {
    value.filter(|price| price.is_finite() && *price > 0.0 && *price < 100_000_000.0)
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
#[serde(rename_all = "camelCase")]
struct ParsedQueryResponse {
    keywords: Option<String>,
    price_min: Option<f64>,
    price_max: Option<f64>,
    min_rating: Option<f64>,
    sort: Option<String>,
    exclude: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct RankResponse {
    items: Vec<RankItem>,
}

#[derive(Deserialize)]
struct RankItem {
    id: String,
    #[serde(default = "default_keep")]
    keep: bool,
    #[serde(default)]
    score: f64,
    #[serde(default)]
    reason: String,
}

fn default_keep() -> bool {
    true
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
    use super::{parse_query_response, parse_rank_response, validate_base_url};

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

    #[test]
    fn parses_query_response_with_markdown_fence() {
        let content = "```json\n{\"keywords\":\"ESP32-C5开发板\",\"priceMin\":null,\"priceMax\":20,\"minRating\":4.8,\"sort\":\"price_asc\",\"exclude\":[\"二手\",\"二手\"]}\n```";
        let parsed = parse_query_response(content).unwrap();
        assert_eq!(parsed.keywords, "ESP32-C5开发板");
        assert_eq!(parsed.price_min, None);
        assert_eq!(parsed.price_max, Some(20.0));
        assert_eq!(parsed.min_rating, Some(4.8));
        assert_eq!(parsed.sort, "price_asc");
        assert_eq!(parsed.exclude, vec!["二手"]);
    }

    #[test]
    fn parses_query_response_with_unknown_sort() {
        let content = r#"{"keywords":"机械键盘","sort":"hot"}"#;
        let parsed = parse_query_response(content).unwrap();
        assert_eq!(parsed.sort, "relevance");
        assert_eq!(parsed.price_max, None);
        assert!(parsed.exclude.is_empty());
    }

    #[test]
    fn swaps_reversed_price_range() {
        let content = r#"{"keywords":"显示器","priceMin":2000,"priceMax":1000}"#;
        let parsed = parse_query_response(content).unwrap();
        assert_eq!(parsed.price_min, Some(1000.0));
        assert_eq!(parsed.price_max, Some(2000.0));
    }

    #[test]
    fn rejects_empty_keywords() {
        let content = r#"{"keywords":"  ","priceMax":20}"#;
        assert!(parse_query_response(content).is_err());
    }

    #[test]
    fn parses_rank_keep_flag() {
        let content = r#"{"items":[
            {"id":"p4","keep":false,"score":100,"reason":"型号不符"},
            {"id":"c5","keep":true,"score":80,"reason":"型号匹配"}
        ]}"#;
        let ranked = parse_rank_response(content).unwrap();
        assert_eq!(ranked.len(), 2);
        assert!(!ranked[0].keep);
        assert!(ranked[1].keep);
    }

    #[test]
    fn defaults_rank_keep_to_true() {
        let content = r#"{"items":[{"id":"a","score":60,"reason":"旧格式"}]}"#;
        let ranked = parse_rank_response(content).unwrap();
        assert!(ranked[0].keep);
    }
}
