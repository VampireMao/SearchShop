use std::collections::HashSet;

use anyhow::Result;
use serde::Deserialize;
use serde_json::Value;

use crate::models::{ProductSeed, SearchSpec};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawProduct {
    item_id: String,
    title: String,
    price_text: String,
    sales_text: String,
    rating_text: String,
    shop_name: String,
    item_url: String,
    image_url: String,
    sponsored: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageState {
    pub url: String,
    pub login_page: bool,
    pub login_text: bool,
    pub has_user: bool,
    pub risk: bool,
    pub title: String,
}

impl PageState {
    pub fn logged_in(&self) -> bool {
        self.has_user && !self.login_page && !self.risk
    }
}

pub fn search_url(spec: &SearchSpec) -> String {
    let mut url = format!(
        "https://s.taobao.com/search?q={}",
        urlencoding::encode(&spec.keywords)
    );
    match spec.sort.as_str() {
        "sales_desc" => url.push_str("&sort=sale-desc"),
        "price_asc" => url.push_str("&sort=price-asc"),
        _ => {}
    }
    url
}

pub fn collect_from_value(value: Value) -> Result<Vec<ProductSeed>> {
    let raw: Vec<RawProduct> = serde_json::from_value(value)?;
    let mut products = Vec::new();
    let mut seen = HashSet::new();

    for item in raw {
        if item.item_id.is_empty() || !seen.insert(item.item_id.clone()) {
            continue;
        }
        let Some(price) = parse_price(&item.price_text) else {
            continue;
        };
        let title = item.title.trim();
        if title.is_empty() {
            continue;
        }

        let shop = item.shop_name.trim();
        let image = item.image_url.trim();

        products.push(ProductSeed {
            site_item_id: item.item_id,
            title: title.to_string(),
            price,
            sales: parse_sales(&item.sales_text),
            rating: item.rating_text.parse::<f64>().ok(),
            shop_name: if shop.is_empty() {
                None
            } else {
                Some(shop.to_string())
            },
            item_url: normalize_url(&item.item_url),
            image_url: if image.is_empty() {
                None
            } else {
                Some(normalize_url(image))
            },
            sponsored: item.sponsored,
            ai_score: None,
            ai_reason: None,
            rank_no: None,
        });
    }

    Ok(products)
}

fn normalize_url(url: &str) -> String {
    let url = url.trim();
    if url.starts_with("//") {
        format!("https:{url}")
    } else if url.starts_with('/') {
        format!("https://s.taobao.com{url}")
    } else {
        url.to_string()
    }
}

fn parse_price(text: &str) -> Option<f64> {
    let cleaned = text.replace(',', "");
    let mut number = String::new();
    let mut started = false;

    for ch in cleaned.chars() {
        if ch.is_ascii_digit() || ch == '.' {
            number.push(ch);
            started = true;
        } else if started {
            break;
        }
    }

    number
        .parse::<f64>()
        .ok()
        .filter(|value| *value > 0.0)
}

fn parse_sales(text: &str) -> Option<i64> {
    let cleaned = text.replace(',', "");
    let mut number = String::new();
    let mut started = false;

    for ch in cleaned.chars() {
        if ch.is_ascii_digit() || ch == '.' {
            number.push(ch);
            started = true;
        } else if started {
            break;
        }
    }

    let value = number.parse::<f64>().ok()?;
    if text.contains('万') {
        Some((value * 10_000.0) as i64)
    } else {
        Some(value as i64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_prices() {
        assert_eq!(parse_price("¥429"), Some(429.0));
        assert_eq!(parse_price("￥1,299.00"), Some(1299.0));
        assert_eq!(parse_price("429-599"), Some(429.0));
        assert_eq!(parse_price(""), None);
    }

    #[test]
    fn parses_sales() {
        assert_eq!(parse_sales("2.1万+人付款"), Some(21_000));
        assert_eq!(parse_sales("500+人付款"), Some(500));
        assert_eq!(parse_sales(""), None);
    }

    #[test]
    fn builds_search_url() {
        let spec = SearchSpec {
            site: "taobao".into(),
            keywords: "机械键盘".into(),
            price_min: None,
            price_max: Some(500.0),
            min_rating: Some(4.8),
            sort: "sales_desc".into(),
            exclude: vec![],
            top_n: 20,
            max_pages: 5,
        };
        let url = search_url(&spec);
        assert!(url.contains("q=%E6%9C%BA%E6%A2%B0%E9%94%AE%E7%9B%98"));
        assert!(url.contains("sort=sale-desc"));
    }

    #[test]
    fn builds_price_asc_url() {
        let spec = SearchSpec {
            site: "taobao".into(),
            keywords: "ESP32S3模组".into(),
            price_min: None,
            price_max: Some(500.0),
            min_rating: None,
            sort: "price_asc".into(),
            exclude: vec![],
            top_n: 20,
            max_pages: 5,
        };
        let url = search_url(&spec);
        assert!(url.contains("sort=price-asc"));
    }
}
