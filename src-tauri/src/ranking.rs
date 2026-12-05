use std::collections::HashMap;

use crate::llm::RankedProduct;
use crate::models::{ProductSeed, SearchSpec, SkuOption};

fn filtered_sorted(products: Vec<ProductSeed>, spec: &SearchSpec) -> Vec<ProductSeed> {
    let mut filtered: Vec<ProductSeed> = products
        .into_iter()
        .filter(|product| !product.sponsored)
        .filter(|product| {
            spec.price_min
                .map(|min| product.price >= min)
                .unwrap_or(true)
        })
        .filter(|product| {
            spec.price_max
                .map(|max| product.price <= max)
                .unwrap_or(true)
        })
        .filter(|product| {
            spec.min_rating
                .map(|min| product.rating.map(|rating| rating >= min).unwrap_or(true))
                .unwrap_or(true)
        })
        .filter(|product| {
            !spec
                .exclude
                .iter()
                .any(|keyword| !keyword.is_empty() && product.title.contains(keyword))
        })
        .collect();

    match spec.sort.as_str() {
        "price_asc" => filtered.sort_by(|left, right| {
            left.price
                .partial_cmp(&right.price)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| {
                    score(right, spec)
                        .partial_cmp(&score(left, spec))
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
        }),
        "sales_desc" => filtered.sort_by(|left, right| {
            right
                .sales
                .unwrap_or(0)
                .cmp(&left.sales.unwrap_or(0))
                .then_with(|| {
                    score(right, spec)
                        .partial_cmp(&score(left, spec))
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
        }),
        "rating_desc" => filtered.sort_by(|left, right| {
            right
                .rating
                .unwrap_or(0.0)
                .partial_cmp(&left.rating.unwrap_or(0.0))
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| {
                    score(right, spec)
                        .partial_cmp(&score(left, spec))
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
        }),
        _ => filtered.sort_by(|left, right| {
            score(right, spec)
                .partial_cmp(&score(left, spec))
                .unwrap_or(std::cmp::Ordering::Equal)
        }),
    }

    filtered
}

pub fn candidates(
    products: Vec<ProductSeed>,
    spec: &SearchSpec,
    limit: usize,
) -> Vec<ProductSeed> {
    let mut items = filtered_sorted(products, spec);
    let tokens: Vec<String> = keyword_tokens(&spec.keywords)
        .iter()
        .map(|token| normalize_for_match(token))
        .filter(|token| !token.is_empty())
        .collect();

    if !tokens.is_empty() && items.len() > 1 {
        items.sort_by(|left, right| {
            relevance_rank(&right.title, &tokens).cmp(&relevance_rank(&left.title, &tokens))
        });
    }

    items.truncate(limit);
    items
}

pub fn select_main_sku<'a>(skus: &'a [SkuOption], keywords: &str) -> Option<&'a SkuOption> {
    let tokens: Vec<String> = keyword_tokens(keywords)
        .iter()
        .map(|token| normalize_for_match(token))
        .filter(|token| !token.is_empty())
        .collect();
    let model_tokens: Vec<&String> = tokens
        .iter()
        .filter(|token| token.chars().any(|ch| ch.is_ascii_digit()))
        .collect();

    let mut valid: Vec<&SkuOption> = skus
        .iter()
        .filter(|sku| sku.price.is_finite() && sku.price > 0.0)
        .collect();
    if valid.is_empty() {
        return None;
    }

    if !model_tokens.is_empty() {
        valid.retain(|sku| {
            let name = normalize_for_match(&sku.name);
            model_tokens
                .iter()
                .any(|token| name.contains(token.as_str()))
        });
        if valid.is_empty() {
            return None;
        }
    }

    let board_keywords = ["开发板", "主板", "核心板", "模块", "模组", "芯片"];
    if board_keywords.iter().any(|word| keywords.contains(word)) {
        let boards: Vec<&SkuOption> = valid
            .iter()
            .copied()
            .filter(|sku| {
                let name = normalize_for_match(&sku.name);
                board_keywords.iter().any(|word| name.contains(word))
            })
            .collect();
        if !boards.is_empty() {
            valid = boards;
        }
    }

    let mut best: Option<(usize, &SkuOption)> = None;
    for sku in valid.iter().copied() {
        let name = normalize_for_match(&sku.name);
        let hits = tokens
            .iter()
            .filter(|token| name.contains(token.as_str()))
            .count();
        let replace = match best {
            None => true,
            Some((best_hits, best_sku)) => {
                hits > best_hits || (hits == best_hits && sku.price < best_sku.price)
            }
        };
        if replace {
            best = Some((hits, sku));
        }
    }

    if let Some((hits, sku)) = best {
        if hits > 0 {
            return Some(sku);
        }
    }

    // 没有命中关键词时取中位价套餐，避免直接落到最低价配件。
    valid.sort_by(|left, right| {
        left.price
            .partial_cmp(&right.price)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    valid.get(valid.len() / 2).copied()
}

fn relevance_rank(title: &str, tokens: &[String]) -> usize {
    let title = normalize_for_match(title);
    tokens
        .iter()
        .filter(|token| title.contains(token.as_str()))
        .count()
}

fn keyword_tokens(keywords: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut mode = 0u8;

    for ch in keywords.chars() {
        let next_mode =
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '+' | '.') {
                1
            } else if is_cjk(ch) {
                2
            } else {
                0
            };

        if next_mode == 0 || next_mode != mode {
            push_token(&mut tokens, &mut current);
            mode = next_mode;
        }
        if next_mode != 0 {
            current.push(ch);
        }
    }
    push_token(&mut tokens, &mut current);
    tokens
}

fn push_token(tokens: &mut Vec<String>, current: &mut String) {
    let token = current
        .trim_matches(|ch: char| matches!(ch, '-' | '_' | '+' | '.'))
        .to_lowercase();
    if token.chars().count() >= 2 {
        tokens.push(token);
    }
    current.clear();
}

fn normalize_for_match(value: &str) -> String {
    value
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || is_cjk(*ch))
        .flat_map(|ch| ch.to_lowercase())
        .collect()
}

fn is_cjk(ch: char) -> bool {
    matches!(ch, '\u{4e00}'..='\u{9fff}')
}

pub fn rank(products: Vec<ProductSeed>, spec: &SearchSpec) -> Vec<ProductSeed> {
    let mut filtered = filtered_sorted(products, spec);
    let limit = spec.top_n.max(1) as usize;
    filtered.truncate(limit);

    for (index, product) in filtered.iter_mut().enumerate() {
        let value = score(product, spec);
        product.rank_no = Some((index + 1) as i64);
        product.ai_score = Some((value * 100.0).round());
        product.ai_reason = Some(reason(product, spec));
    }

    filtered
}

pub fn apply_llm_scores(
    mut products: Vec<ProductSeed>,
    scores: &[RankedProduct],
    spec: &SearchSpec,
) -> Vec<ProductSeed> {
    let map: HashMap<&str, &RankedProduct> = scores
        .iter()
        .map(|score| (score.id.as_str(), score))
        .collect();

    products.retain(|product| {
        map.get(product.site_item_id.as_str())
            .map(|ranked| ranked.keep)
            .unwrap_or(true)
    });

    for product in &mut products {
        if let Some(ranked) = map.get(product.site_item_id.as_str()) {
            product.ai_score = Some(ranked.score.clamp(0.0, 100.0));
            product.ai_reason = Some(ranked.reason.clone());
        } else {
            product.ai_score = Some((score(product, spec) * 100.0).round());
            product.ai_reason = Some(reason(product, spec));
        }
    }

    demote_price_outliers(&mut products);

    products.sort_by(|left, right| {
        right
            .ai_score
            .partial_cmp(&left.ai_score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let limit = spec.top_n.max(1) as usize;
    products.truncate(limit);

    for (index, product) in products.iter_mut().enumerate() {
        product.rank_no = Some((index + 1) as i64);
    }

    products
}

fn demote_price_outliers(products: &mut [ProductSeed]) {
    if products.len() < 5 {
        return;
    }

    let mut prices: Vec<f64> = products
        .iter()
        .map(|product| product.price)
        .filter(|price| price.is_finite() && *price > 0.0)
        .collect();
    if prices.len() < 5 {
        return;
    }
    prices.sort_by(|left, right| {
        left.partial_cmp(right)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let median = prices[prices.len() / 2];
    if median <= 0.0 {
        return;
    }

    let threshold = median * 0.4;
    for product in products {
        if product.price <= 0.0 || product.price >= threshold {
            continue;
        }
        if let Some(score) = product.ai_score {
            product.ai_score = Some(score.min(30.0));
        }
        let note = "价格疑似最低 SKU（配件）价，谨慎参考";
        product.ai_reason = Some(match product.ai_reason.take() {
            Some(reason) if !reason.trim().is_empty() => format!("{note}；{reason}"),
            _ => note.to_string(),
        });
    }
}

fn score(product: &ProductSeed, spec: &SearchSpec) -> f64 {
    let sales = product.sales.unwrap_or(0) as f64;
    let sales_score = (sales.ln_1p() / 100_000_f64.ln_1p()).clamp(0.0, 1.0);

    let rating_score = product
        .rating
        .map(|rating| ((rating - 4.0) / 1.0).clamp(0.0, 1.0))
        .unwrap_or(0.55);

    let price_score = spec
        .price_max
        .map(|max| {
            if max <= 0.0 {
                0.5
            } else {
                0.5 + 0.5 * (1.0 - (product.price / max).clamp(0.0, 1.0))
            }
        })
        .unwrap_or(0.7);

    sales_score * 0.55 + rating_score * 0.25 + price_score * 0.20
}

fn reason(product: &ProductSeed, spec: &SearchSpec) -> String {
    let mut parts = Vec::new();
    if let Some(sales) = product.sales {
        parts.push(format!("销量 {}", format_sales(sales)));
    }
    if let Some(rating) = product.rating {
        parts.push(format!("评分 {rating:.1}"));
    }
    parts.push(format!("价格 ¥{:.0}", product.price));

    let highlight = if product.sales.unwrap_or(0) >= 30_000 {
        "销量表现突出"
    } else if product.rating.map(|rating| rating >= 4.8).unwrap_or(false) {
        "评分较高"
    } else if spec
        .price_max
        .map(|max| product.price <= max * 0.7)
        .unwrap_or(false)
    {
        "价格有优势"
    } else {
        "综合表现均衡"
    };

    parts.push(highlight.to_string());
    parts.join("，")
}

fn format_sales(sales: i64) -> String {
    if sales >= 10_000 {
        format!("{:.1}万", sales as f64 / 10_000.0)
    } else {
        sales.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::{apply_llm_scores, candidates, select_main_sku};
    use crate::llm::RankedProduct;
    use crate::models::{ProductSeed, SearchSpec, SkuOption};

    fn spec() -> SearchSpec {
        SearchSpec {
            site: "taobao".into(),
            keywords: "ESP32-C5开发板".into(),
            price_min: None,
            price_max: None,
            min_rating: None,
            sort: "price_asc".into(),
            exclude: vec![],
            top_n: 20,
            max_pages: 5,
        }
    }

    fn product(id: &str, title: &str, price: f64) -> ProductSeed {
        ProductSeed {
            site_item_id: id.into(),
            title: title.into(),
            price,
            sales: Some(100),
            rating: Some(4.8),
            shop_name: None,
            item_url: String::new(),
            image_url: None,
            sponsored: false,
            ai_score: None,
            ai_reason: None,
            rank_no: None,
        }
    }

    #[test]
    fn drops_products_marked_irrelevant() {
        let products = vec![
            product("p4", "ESP32-P4开发板", 5.0),
            product("c5", "ESP32-C5开发板", 14.0),
        ];
        let scores = vec![
            RankedProduct {
                id: "p4".into(),
                keep: false,
                score: 100.0,
                reason: "型号不符".into(),
            },
            RankedProduct {
                id: "c5".into(),
                keep: true,
                score: 80.0,
                reason: "型号匹配".into(),
            },
        ];

        let ranked = apply_llm_scores(products, &scores, &spec());
        assert_eq!(ranked.len(), 1);
        assert_eq!(ranked[0].site_item_id, "c5");
        assert_eq!(ranked[0].rank_no, Some(1));
    }

    #[test]
    fn candidates_prioritize_keyword_matching_titles() {
        let products = vec![
            product("p4", "ESP32-P4开发板", 5.0),
            product("c3", "ESP32-C3开发板", 5.0),
            product("c5", "ESP32-C5开发板", 14.0),
        ];

        let picked = candidates(products, &spec(), 2);
        assert_eq!(picked.len(), 2);
        assert_eq!(picked[0].site_item_id, "c5");
    }

    #[test]
    fn selects_board_sku_instead_of_accessory() {
        let skus = vec![
            SkuOption {
                name: "2.4G折叠天线+IPX线".into(),
                price: 4.4,
            },
            SkuOption {
                name: "ESP32-C5-N4开发板排针未焊接".into(),
                price: 28.8,
            },
            SkuOption {
                name: "ESP32-C5-N8R8开发板排针未焊接".into(),
                price: 30.0,
            },
        ];

        let selected = select_main_sku(&skus, "ESP32-C5开发板").unwrap();
        assert_eq!(selected.name, "ESP32-C5-N4开发板排针未焊接");
    }

    #[test]
    fn does_not_pick_sku_with_other_model() {
        let skus = vec![SkuOption {
            name: "ESP32-P4开发板".into(),
            price: 5.0,
        }];
        assert!(select_main_sku(&skus, "ESP32-C5开发板").is_none());
    }

    #[test]
    fn demotes_suspicious_low_price() {
        let products = vec![
            product("a", "ESP32-C5开发板", 4.4),
            product("b", "ESP32-C5开发板", 22.0),
            product("c", "ESP32-C5开发板", 22.0),
            product("d", "ESP32-C5开发板", 23.0),
            product("e", "ESP32-C5开发板", 24.0),
        ];
        let scores = vec![
            RankedProduct {
                id: "a".into(),
                keep: true,
                score: 100.0,
                reason: "价格最低".into(),
            },
            RankedProduct {
                id: "b".into(),
                keep: true,
                score: 60.0,
                reason: "匹配".into(),
            },
            RankedProduct {
                id: "c".into(),
                keep: true,
                score: 60.0,
                reason: "匹配".into(),
            },
            RankedProduct {
                id: "d".into(),
                keep: true,
                score: 60.0,
                reason: "匹配".into(),
            },
            RankedProduct {
                id: "e".into(),
                keep: true,
                score: 60.0,
                reason: "匹配".into(),
            },
        ];

        let ranked = apply_llm_scores(products, &scores, &spec());
        assert_eq!(ranked.last().unwrap().site_item_id, "a");
        assert!(ranked
            .last()
            .unwrap()
            .ai_reason
            .as_deref()
            .unwrap()
            .contains("配件"));
    }
}
