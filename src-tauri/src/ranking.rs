use std::collections::HashMap;

use crate::llm::RankedProduct;
use crate::models::{ProductSeed, SearchSpec};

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
    items.truncate(limit);
    items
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

    for product in &mut products {
        if let Some(ranked) = map.get(product.site_item_id.as_str()) {
            product.ai_score = Some(ranked.score.clamp(0.0, 100.0));
            product.ai_reason = Some(ranked.reason.clone());
        } else {
            product.ai_score = Some((score(product, spec) * 100.0).round());
            product.ai_reason = Some(reason(product, spec));
        }
    }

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
