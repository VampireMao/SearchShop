CREATE TABLE IF NOT EXISTS tasks (
    id TEXT PRIMARY KEY,
    site TEXT NOT NULL,
    query TEXT NOT NULL,
    spec_json TEXT NOT NULL,
    status TEXT NOT NULL,
    progress INTEGER NOT NULL DEFAULT 0,
    total INTEGER NOT NULL DEFAULT 0,
    error TEXT,
    created_at TEXT NOT NULL,
    started_at TEXT,
    finished_at TEXT
);

CREATE TABLE IF NOT EXISTS task_steps (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    kind TEXT NOT NULL,
    status TEXT NOT NULL,
    message TEXT NOT NULL,
    screenshot_path TEXT,
    created_at TEXT NOT NULL,
    FOREIGN KEY (task_id) REFERENCES tasks(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS products (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id TEXT NOT NULL,
    site_item_id TEXT NOT NULL,
    title TEXT NOT NULL,
    price REAL NOT NULL,
    sales INTEGER,
    rating REAL,
    shop_name TEXT,
    item_url TEXT NOT NULL,
    image_url TEXT,
    sponsored INTEGER NOT NULL DEFAULT 0,
    ai_score REAL,
    ai_reason TEXT,
    rank_no INTEGER,
    raw_json TEXT,
    FOREIGN KEY (task_id) REFERENCES tasks(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_products_task ON products(task_id);
CREATE INDEX IF NOT EXISTS idx_steps_task ON task_steps(task_id);

CREATE TABLE IF NOT EXISTS site_sessions (
    site TEXT PRIMARY KEY,
    profile_dir TEXT NOT NULL,
    browser TEXT,
    last_login_at TEXT,
    status TEXT NOT NULL DEFAULT 'unknown'
);

CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS llm_cache (
    key TEXT PRIMARY KEY,
    response_json TEXT NOT NULL,
    created_at TEXT NOT NULL
);
