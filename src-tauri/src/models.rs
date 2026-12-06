use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchSpec {
    pub site: String,
    pub keywords: String,
    pub price_min: Option<f64>,
    pub price_max: Option<f64>,
    pub min_rating: Option<f64>,
    pub sort: String,
    #[serde(default)]
    pub exclude: Vec<String>,
    pub top_n: i64,
    pub max_pages: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct TaskRow {
    pub id: String,
    pub site: String,
    pub query: String,
    pub status: String,
    pub progress: i64,
    pub total: i64,
    pub error: Option<String>,
    pub created_at: String,
    pub finished_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct TaskStep {
    pub id: i64,
    pub task_id: String,
    pub seq: i64,
    pub kind: String,
    pub status: String,
    pub message: String,
    pub screenshot_path: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Product {
    pub id: i64,
    pub task_id: String,
    pub site_item_id: String,
    pub title: String,
    pub price: f64,
    pub sales: Option<i64>,
    pub rating: Option<f64>,
    pub shop_name: Option<String>,
    pub item_url: String,
    pub image_url: Option<String>,
    pub sponsored: bool,
    pub ai_score: Option<f64>,
    pub ai_reason: Option<String>,
    pub rank_no: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkuOption {
    pub name: String,
    pub price: f64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkuInspection {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub skus: Vec<SkuOption>,
    #[serde(default)]
    pub shipping: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskDetail {
    pub task: TaskRow,
    pub steps: Vec<TaskStep>,
    pub products: Vec<Product>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskEvent {
    pub task_id: String,
    pub kind: String,
    pub status: String,
    pub message: String,
    pub progress: i64,
    pub total: i64,
    pub step: Option<TaskStep>,
    pub product: Option<Product>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preferences {
    pub background_search: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub demo_mode: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserInfo {
    pub kind: String,
    pub path: String,
    pub connected: bool,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct ProductSeed {
    pub site_item_id: String,
    pub title: String,
    pub price: f64,
    pub sales: Option<i64>,
    pub rating: Option<f64>,
    pub shop_name: Option<String>,
    pub item_url: String,
    pub image_url: Option<String>,
    pub sponsored: bool,
    pub ai_score: Option<f64>,
    pub ai_reason: Option<String>,
    pub rank_no: Option<i64>,
}
