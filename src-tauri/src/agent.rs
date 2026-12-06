use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{anyhow, Result};
use serde_json::json;
use sqlx::SqlitePool;
use tauri::{AppHandle, Emitter};
use tokio::sync::mpsc;

use crate::bridge::ExtensionBridge;
use crate::db;
use crate::llm;
use crate::models::{BrowserInfo, Product, ProductSeed, SearchSpec, TaskEvent, TaskStep};
use crate::ranking;
use crate::taobao;

pub enum AgentCommand {
    Connect,
    Start { task_id: String },
    Cancel { task_id: String },
}

pub struct AgentContext {
    pub app: AppHandle,
    pub db: SqlitePool,
    pub cancelled: Arc<Mutex<HashSet<String>>>,
    pub resume: Arc<Mutex<HashSet<String>>>,
    pub bridge: ExtensionBridge,
}

pub async fn run_agent(ctx: AgentContext, mut rx: mpsc::Receiver<AgentCommand>) {
    while let Some(command) = rx.recv().await {
        match command {
            AgentCommand::Connect => {
                if let Err(error) = connect_browser(&ctx).await {
                    report_browser_error(&ctx, &error.to_string());
                }
            }
            AgentCommand::Start { task_id } => {
                ctx.cancelled.lock().unwrap().remove(&task_id);
                ctx.resume.lock().unwrap().remove(&task_id);
                let result = run_real_task(&ctx, &task_id).await;
                finish_task(&ctx, &task_id, result).await;
            }
            AgentCommand::Cancel { task_id } => {
                ctx.cancelled.lock().unwrap().insert(task_id);
            }
        }
    }
}

async fn connect_browser(ctx: &AgentContext) -> Result<()> {
    if !ctx.bridge.is_connected() {
        return Err(anyhow!(
            "浏览器扩展未连接。请先在 Edge/Chrome 的扩展管理页加载 extension 目录。"
        ));
    }

    open_url(
        ctx,
        "https://www.taobao.com",
        Duration::from_secs(40),
        false,
    )
    .await?;
    let _ = ctx
        .bridge
        .call("focus", json!({}), Duration::from_secs(10))
        .await;
    Ok(())
}

async fn open_url(
    ctx: &AgentContext,
    url: &str,
    timeout: Duration,
    background: bool,
) -> Result<()> {
    let _ = ctx
        .bridge
        .call(
            "open",
            json!({ "url": url, "background": background }),
            timeout,
        )
        .await?;
    Ok(())
}

async fn get_state(ctx: &AgentContext) -> Result<taobao::PageState> {
    let data = ctx
        .bridge
        .call("state", json!({}), Duration::from_secs(15))
        .await?;
    Ok(serde_json::from_value(data)?)
}

async fn collect_page(ctx: &AgentContext) -> Result<(Vec<ProductSeed>, usize)> {
    let data = ctx
        .bridge
        .call("extract", json!({}), Duration::from_secs(20))
        .await?;
    let raw_count = data.as_array().map(|items| items.len()).unwrap_or(0);
    Ok((taobao::collect_from_value(data)?, raw_count))
}

async fn next_page(ctx: &AgentContext, page_no: i64) -> Result<bool> {
    let data = ctx
        .bridge
        .call("next", json!({ "page": page_no }), Duration::from_secs(40))
        .await?;
    Ok(data
        .get("advanced")
        .and_then(|value| value.as_bool())
        .unwrap_or(false))
}

async fn run_real_task(ctx: &AgentContext, task_id: &str) -> Result<()> {
    let background = db::get_setting(&ctx.db, "background_search")
        .await?
        .as_deref()
        != Some("false");

    let result = run_real_task_inner(ctx, task_id, background).await;

    if background {
        let _ = ctx
            .bridge
            .call("close", json!({}), Duration::from_secs(10))
            .await;
    }

    result
}

async fn run_real_task_inner(
    ctx: &AgentContext,
    task_id: &str,
    background: bool,
) -> Result<()> {
    let task = db::get_task(&ctx.db, task_id).await?;
    let mut spec = db::get_task_spec(&ctx.db, task_id).await?;
    let total = task.total.max(1);

    if task.status == "cancelled" {
        return Err(anyhow!("任务已取消"));
    }
    if !ctx.bridge.is_connected() {
        return Err(anyhow!(
            "浏览器扩展未连接。请先在 Edge/Chrome 的扩展管理页加载 extension 目录。"
        ));
    }

    db::set_task_status(&ctx.db, task_id, "running", None).await?;
    emit_state(ctx, task_id, "running", "任务已启动", 0, total);

    let parse_step = db::insert_step(
        &ctx.db,
        task_id,
        1,
        "parse",
        "active",
        "正在解析搜索需求…",
    )
    .await?;
    emit_step(ctx, task_id, parse_step.clone(), "running", total);

    let mut parse_message = format!("本地解析：{}", describe_spec(&spec));
    let settings = llm::load_settings(&ctx.db).await.ok();
    if settings.as_ref().map(llm::is_configured).unwrap_or(false) {
        match llm::parse_search_spec(&ctx.db, &task.query).await {
            Ok(parsed) => {
                apply_parsed_query(&mut spec, parsed);
                db::update_task_spec(&ctx.db, task_id, &spec).await?;
                parse_message = format!("AI 解析：{}", describe_spec(&spec));
            }
            Err(error) => {
                parse_message = format!(
                    "AI 解析失败，使用本地解析：{}（{}）",
                    describe_spec(&spec),
                    truncate_text(&error.to_string(), 80)
                );
            }
        }
    }

    if is_cancelled(ctx, task_id) {
        db::update_step_status(&ctx.db, parse_step.id, "cancelled").await?;
        return Err(anyhow!("任务已取消"));
    }

    db::update_step_message(&ctx.db, parse_step.id, &parse_message).await?;
    db::update_step_status(&ctx.db, parse_step.id, "done").await?;
    let mut done_parse_step = parse_step;
    done_parse_step.status = "done".to_string();
    done_parse_step.message = parse_message;
    emit_step(ctx, task_id, done_parse_step, "running", total);

    run_step(
        ctx,
        task_id,
        2,
        "browser",
        "连接浏览器扩展",
        200,
        total,
    )
    .await?;

    open_url(
        ctx,
        &taobao::search_url(&spec),
        Duration::from_secs(40),
        background,
    )
    .await?;

    run_step(
        ctx,
        task_id,
        3,
        "login",
        "检查登录状态",
        200,
        total,
    )
    .await?;
    wait_for_ready(ctx, task_id, 4, total).await?;

    // 登录后页面可能仍停在登录页，重新打开一次搜索页。
    open_url(
        ctx,
        &taobao::search_url(&spec),
        Duration::from_secs(40),
        background,
    )
    .await?;
    tokio::time::sleep(Duration::from_millis(1200)).await;

    let mut all_products = Vec::new();
    let mut seen = HashSet::new();
    let mut collected_pages = 0i64;

    for page_no in 1..=total {
        if is_cancelled(ctx, task_id) {
            return Err(anyhow!("任务已取消"));
        }

        let state = get_state(ctx).await?;
        if state.risk || !state.logged_in() {
            wait_for_ready(ctx, task_id, 19, total).await?;
            open_url(
                ctx,
                &taobao::search_url(&spec),
                Duration::from_secs(40),
                background,
            )
            .await?;
            tokio::time::sleep(Duration::from_millis(1200)).await;
        }

        let (mut page_products, mut raw_count) = collect_page(ctx).await?;
        if page_products.is_empty() {
            tokio::time::sleep(Duration::from_millis(1800)).await;
            let (retry_products, retry_raw_count) = collect_page(ctx).await?;
            page_products = retry_products;
            raw_count = retry_raw_count;
        }

        let message = format!(
            "采集第 {page_no}/{total} 页，原始 {} 条，解析 {} 条",
            raw_count,
            page_products.len()
        );
        let seq = 10 + page_no;
        let step = db::insert_step(&ctx.db, task_id, seq, "collect", "done", &message).await?;
        emit_step(ctx, task_id, step, "running", total);

        for product in page_products {
            if seen.insert(product.site_item_id.clone()) {
                all_products.push(product);
            }
        }

        collected_pages = page_no;
        db::update_task_progress(&ctx.db, task_id, page_no, total).await?;
        emit_progress(ctx, task_id, page_no, total, &message);

        if page_no >= total {
            break;
        }

        let advanced = next_page(ctx, page_no + 1).await?;
        if !advanced {
            break;
        }

        let delay = 2_000 + (page_no as u64 * 317) % 2_500;
        tokio::time::sleep(Duration::from_millis(delay)).await;
    }

    if all_products.is_empty() {
        return Err(anyhow!(
            "没有提取到商品。可能是未登录、页面结构变化或触发风控，请在你的浏览器里检查淘宝页面。"
        ));
    }

    let candidates = ranking::candidates(all_products, &spec, 60);
    if candidates.is_empty() {
        return Err(anyhow!(
            "采集到商品，但没有符合价格 / 评分 / 排除条件的商品。"
        ));
    }

    let rank_step = db::insert_step(&ctx.db, task_id, 20, "rank", "active", "正在排序…").await?;
    emit_step(ctx, task_id, rank_step.clone(), "running", total);

    let settings = llm::load_settings(&ctx.db).await.ok();
    let use_llm = settings
        .as_ref()
        .map(llm::is_configured)
        .unwrap_or(false);

    let (ranked, rank_message) = if use_llm {
        let model = settings
            .as_ref()
            .map(|settings| settings.model.clone())
            .unwrap_or_default();

        match llm::rank_products(&ctx.db, &task.query, &spec, &candidates).await {
            Ok(scores) => {
                let products = ranking::apply_llm_scores(candidates, &scores, &spec);
                let message = format!(
                    "候选 {} 条 · AI 重排（{}）· 入选 {} 条",
                    seen.len(),
                    model,
                    products.len()
                );
                (products, message)
            }
            Err(error) => {
                let products = ranking::rank(candidates, &spec);
                let message = format!(
                    "AI 重排失败，已回退本地排序：{}",
                    truncate_text(&error.to_string(), 120)
                );
                (products, message)
            }
        }
    } else {
        let products = ranking::rank(candidates, &spec);
        let message = format!(
            "候选 {} 条 · 本地综合排序（未配置模型）· 入选 {} 条",
            seen.len(),
            products.len()
        );
        (products, message)
    };

    if ranked.is_empty() {
        return Err(anyhow!("没有符合筛选条件的商品。"));
    }

    db::update_step_message(&ctx.db, rank_step.id, &rank_message).await?;
    db::update_step_status(&ctx.db, rank_step.id, "done").await?;
    let mut done_step = rank_step;
    done_step.status = "done".to_string();
    done_step.message = rank_message.clone();
    emit_step(ctx, task_id, done_step, "running", total);

    for product in &ranked {
        let inserted = db::insert_product(&ctx.db, task_id, product).await?;
        emit_product(ctx, task_id, inserted, total);
    }

    db::update_task_progress(&ctx.db, task_id, collected_pages, total).await?;
    db::set_task_status(&ctx.db, task_id, "done", None).await?;
    emit_state(ctx, task_id, "done", "任务完成", collected_pages, total);

    Ok(())
}

async fn wait_for_ready(
    ctx: &AgentContext,
    task_id: &str,
    seq: i64,
    total: i64,
) -> Result<()> {
    let state = get_state(ctx).await?;
    if state.logged_in() {
        return Ok(());
    }

    let reason = if state.risk {
        "检测到验证码 / 风控，请处理"
    } else if state.login_page || state.login_text {
        "请登录淘宝"
    } else {
        "请确认页面已登录"
    };
    let page_title = if state.title.trim().is_empty() {
        state.url.as_str()
    } else {
        state.title.as_str()
    };
    let wait_message = format!("{reason} · {page_title}");

    let step = db::insert_step(
        &ctx.db,
        task_id,
        seq,
        "login",
        "active",
        &wait_message,
    )
    .await?;
    emit_step(ctx, task_id, step.clone(), "running", total);
    db::set_task_status(&ctx.db, task_id, "waiting_human", None).await?;
    emit_state(
        ctx,
        task_id,
        "waiting_human",
        "需要人工登录或验证",
        0,
        total,
    );

    let _ = ctx
        .bridge
        .call("focus", json!({}), Duration::from_secs(10))
        .await;

    loop {
        if is_cancelled(ctx, task_id) {
            return Err(anyhow!("任务已取消"));
        }
        if take_resume(ctx, task_id) {
            break;
        }

        match get_state(ctx).await {
            Ok(current) if current.logged_in() => break,
            Ok(_) => {}
            Err(error) => return Err(error),
        }

        tokio::time::sleep(Duration::from_secs(2)).await;
    }

    db::update_step_status(&ctx.db, step.id, "done").await?;
    let mut done_step = step;
    done_step.status = "done".to_string();
    emit_step(ctx, task_id, done_step, "running", total);

    db::set_task_status(&ctx.db, task_id, "running", None).await?;
    emit_state(ctx, task_id, "running", "人工处理完成，继续执行", 0, total);

    Ok(())
}

async fn run_step(
    ctx: &AgentContext,
    task_id: &str,
    seq: i64,
    kind: &str,
    message: &str,
    delay_ms: u64,
    total: i64,
) -> Result<TaskStep> {
    if is_cancelled(ctx, task_id) {
        return Err(anyhow!("任务已取消"));
    }

    let step = db::insert_step(&ctx.db, task_id, seq, kind, "active", message).await?;
    emit_step(ctx, task_id, step.clone(), "running", total);
    tokio::time::sleep(Duration::from_millis(delay_ms)).await;

    if is_cancelled(ctx, task_id) {
        db::update_step_status(&ctx.db, step.id, "cancelled").await?;
        return Err(anyhow!("任务已取消"));
    }

    db::update_step_status(&ctx.db, step.id, "done").await?;
    let mut done_step = step;
    done_step.status = "done".to_string();
    emit_step(ctx, task_id, done_step.clone(), "running", total);

    Ok(done_step)
}

fn is_cancelled(ctx: &AgentContext, task_id: &str) -> bool {
    ctx.cancelled
        .lock()
        .map(|set| set.contains(task_id))
        .unwrap_or(false)
}

fn take_resume(ctx: &AgentContext, task_id: &str) -> bool {
    ctx.resume
        .lock()
        .map(|mut set| set.remove(task_id))
        .unwrap_or(false)
}

fn apply_parsed_query(spec: &mut SearchSpec, parsed: llm::ParsedQuery) {
    if !parsed.keywords.trim().is_empty() {
        spec.keywords = parsed.keywords;
    }
    if parsed.price_min.is_some() {
        spec.price_min = parsed.price_min;
    }
    if parsed.price_max.is_some() {
        spec.price_max = parsed.price_max;
    }
    if parsed.min_rating.is_some() {
        spec.min_rating = parsed.min_rating;
    }
    if parsed.sort != "relevance" {
        spec.sort = parsed.sort;
    }
    if !parsed.exclude.is_empty() {
        spec.exclude = parsed.exclude;
    }
}

fn describe_spec(spec: &SearchSpec) -> String {
    let mut parts = vec![format!("「{}」", spec.keywords)];
    if let Some(min) = spec.price_min {
        parts.push(format!("≥{min} 元"));
    }
    if let Some(max) = spec.price_max {
        parts.push(format!("≤{max} 元"));
    }
    if let Some(rating) = spec.min_rating {
        parts.push(format!("评分≥{rating}"));
    }
    parts.push(
        match spec.sort.as_str() {
            "price_asc" => "价格升序",
            "sales_desc" => "销量优先",
            "rating_desc" => "评分优先",
            _ => "综合排序",
        }
        .to_string(),
    );
    if !spec.exclude.is_empty() {
        parts.push(format!("排除：{}", spec.exclude.join("、")));
    }
    parts.join(" · ")
}

fn truncate_text(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

fn report_browser_error(ctx: &AgentContext, message: &str) {
    let info = BrowserInfo {
        kind: "浏览器扩展".to_string(),
        path: String::new(),
        connected: false,
        message: message.to_string(),
    };
    let _ = ctx.app.emit("browser://status", info);
}

async fn finish_task(ctx: &AgentContext, task_id: &str, result: Result<()>) {
    if let Err(error) = result {
        let message = error.to_string();
        if message == "任务已取消" {
            let _ = db::set_task_status(&ctx.db, task_id, "cancelled", None).await;
            emit_state(ctx, task_id, "cancelled", "任务已取消", 0, 0);
        } else {
            let _ = db::set_task_status(&ctx.db, task_id, "failed", Some(&message)).await;
            emit_event(
                ctx,
                kind_event(task_id, "error", "failed", &message, 0, 0, None, None),
            );
        }
    }
}

fn emit_state(
    ctx: &AgentContext,
    task_id: &str,
    status: &str,
    message: &str,
    progress: i64,
    total: i64,
) {
    emit_event(
        ctx,
        kind_event(task_id, "state", status, message, progress, total, None, None),
    );
}

fn emit_step(ctx: &AgentContext, task_id: &str, step: TaskStep, status: &str, total: i64) {
    let message = step.message.clone();
    emit_event(
        ctx,
        kind_event(task_id, "step", status, &message, 0, total, Some(step), None),
    );
}

fn emit_progress(
    ctx: &AgentContext,
    task_id: &str,
    progress: i64,
    total: i64,
    message: &str,
) {
    emit_event(
        ctx,
        kind_event(
            task_id,
            "progress",
            "running",
            message,
            progress,
            total,
            None,
            None,
        ),
    );
}

fn emit_product(ctx: &AgentContext, task_id: &str, product: Product, total: i64) {
    emit_event(
        ctx,
        kind_event(
            task_id,
            "product",
            "running",
            "发现商品",
            total,
            total,
            None,
            Some(product),
        ),
    );
}

fn kind_event(
    task_id: &str,
    kind: &str,
    status: &str,
    message: &str,
    progress: i64,
    total: i64,
    step: Option<TaskStep>,
    product: Option<Product>,
) -> TaskEvent {
    TaskEvent {
        task_id: task_id.to_string(),
        kind: kind.to_string(),
        status: status.to_string(),
        message: message.to_string(),
        progress,
        total,
        step,
        product,
    }
}

fn emit_event(ctx: &AgentContext, event: TaskEvent) {
    let _ = ctx.app.emit("task://event", event);
}
