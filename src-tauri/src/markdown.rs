use std::fmt::Write;

use crate::models::{Product, TaskRow};

fn site_name(site: &str) -> &'static str {
    match site {
        "taobao" => "淘宝",
        "jd" => "京东",
        _ => "购物站",
    }
}

fn status_name(status: &str) -> &'static str {
    match status {
        "queued" => "排队中",
        "running" => "运行中",
        "waiting_human" => "等待人工",
        "done" => "已完成",
        "failed" => "失败",
        "cancelled" => "已取消",
        _ => "未知",
    }
}

pub fn render(task: &TaskRow, products: &[Product]) -> String {
    let mut md = String::new();
    let _ = writeln!(md, "# {}搜索：{}", site_name(&task.site), task.query);
    let _ = writeln!(md);
    let _ = writeln!(
        md,
        "> 采集时间：{} · 状态：{} · 结果：{} 条",
        task.created_at,
        status_name(&task.status),
        products.len()
    );
    let _ = writeln!(md);

    let top = products.iter().take(20).collect::<Vec<_>>();
    let _ = writeln!(md, "## 推荐 Top {}", top.len());
    let _ = writeln!(md);
    let _ = writeln!(md, "| # | 商品 | 价格 | 销量 | 评分 | 排序理由 |");
    let _ = writeln!(md, "|---|------|------|------|------|---------|");
    for product in &top {
        let title = product.title.replace('|', "\\|");
        let sales = product
            .sales
            .map(|value| value.to_string())
            .unwrap_or_else(|| "-".to_string());
        let rating = product
            .rating
            .map(|value| format!("{value:.1}"))
            .unwrap_or_else(|| "-".to_string());
        let reason = product
            .ai_reason
            .clone()
            .unwrap_or_default()
            .replace('|', "\\|");
        let _ = writeln!(
            md,
            "| {} | [{}]({}) | ¥{:.2} | {} | {} | {} |",
            product.rank_no.unwrap_or(0),
            title,
            product.item_url,
            product.price,
            sales,
            rating,
            reason
        );
    }

    let _ = writeln!(md);
    let _ = writeln!(md, "## 全部结果");
    let _ = writeln!(md);
    let _ = writeln!(md, "| 商品 | 价格 | 销量 | 评分 | 店铺 |");
    let _ = writeln!(md, "|------|------|------|------|------|");
    for product in products {
        let title = product.title.replace('|', "\\|");
        let sales = product
            .sales
            .map(|value| value.to_string())
            .unwrap_or_else(|| "-".to_string());
        let rating = product
            .rating
            .map(|value| format!("{value:.1}"))
            .unwrap_or_else(|| "-".to_string());
        let shop = product
            .shop_name
            .clone()
            .unwrap_or_else(|| "-".to_string())
            .replace('|', "\\|");
        let _ = writeln!(
            md,
            "| [{}]({}) | ¥{:.2} | {} | {} | {} |",
            title, product.item_url, product.price, sales, rating, shop
        );
    }

    let _ = writeln!(md);
    let _ = writeln!(md, "---");
    let _ = writeln!(md, "由 SearchShop 生成");
    md
}
