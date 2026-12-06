# 架构说明

本文说明 SearchShop 的模块划分、一次搜索的完整数据流、浏览器桥协议、数据库结构和关键实现取舍。面向想参与开发或排查问题的读者。

## 1. 目标与非目标

**目标**

- 复用用户已经登录的日常浏览器，避免无头登录和 Cookie 导出。
- 把自然语言需求转换成可执行的搜索条件。
- 在淘宝搜索页采集多页商品，过滤广告并按条件筛选。
- 用本地或 OpenAI 兼容模型做最终重排，并保留本地回退。
- 所有任务、步骤和结果落在本机 SQLite，可导出 Markdown。

**非目标**

- 不绕过登录、验证码或风控。
- 不做大规模、多账号、分布式采集。
- 不提供云端账号、同步或遥测。
- 不保证适配所有淘宝/天猫页面变体。

## 2. 组件图

```mermaid
flowchart LR
  UI["Vue 3 + TypeScript<br/>三栏工作台"] -->|Tauri IPC| Agent["Rust Agent<br/>任务队列 / 编排"]
  Agent --> DB[("SQLite<br/>tasks / steps / products / settings")]
  Agent <-->|"WebSocket<br/>127.0.0.1:17890"| Bridge["ExtensionBridge"]
  Bridge <--> Ext["Edge/Chrome MV3 扩展"]
  Ext <-->|"DOM / tabs"| Taobao["淘宝搜索页"]
  Agent -->|"OpenAI-compatible<br/>/chat/completions"| LLM["本地 / 远程模型"]
  Agent --> Export["Markdown 导出"]
```

| 层 | 技术 | 职责 |
| --- | --- | --- |
| 桌面壳 | Tauri 2 | 原生窗口、IPC、资源打包 |
| 前端 | Vue 3、TypeScript、Pinia、Naive UI、Vite | 输入、任务时间线、结果、设置、导出 |
| 后端 | Rust、Tokio、SQLx、tokio-tungstenite | 任务编排、桥接、解析、筛选、排序、导出 |
| 浏览器扩展 | Manifest V3（Edge/Chrome） | 打开页面、读取状态、滚动提取商品 |
| 模型 | 任意 OpenAI 兼容 `/chat/completions` | 候选商品重排 |
| 存储 | SQLite | 任务、步骤、商品、设置 |

## 3. 一次搜索的时序

```mermaid
sequenceDiagram
  autonumber
  actor U as 用户
  participant UI as Vue UI
  participant A as Rust Agent
  participant B as Bridge :17890
  participant E as 浏览器扩展
  participant T as 淘宝
  participant L as LLM
  participant DB as SQLite

  U->>UI: 输入自然语言，点击开始
  UI->>UI: 解析关键词 / 价格 / 评分 / 排序
  UI->>A: create_task(SearchSpec)
  A->>DB: 写入 tasks
  A->>B: open(search_url)
  B->>E: action=open
  E->>T: 打开搜索页
  A->>E: action=state
  E-->>A: 登录 / 风控 / 标题
  alt 需要人工
    A->>DB: waiting_human + 步骤
    U->>E: 登录、扫码或滑块
    U->>UI: 点击继续
    UI->>A: resume_task
  end
  loop 最多 5 页
    A->>E: action=extract
    E->>T: 滚动 + 逐屏累积
    E-->>A: 商品 JSON
    A->>DB: 步骤 / 候选商品
    A->>E: action=next
  end
  A->>A: 去重 / 过滤 / 取候选
  A->>L: POST /chat/completions
  L-->>A: JSON 分数 + 理由
  A->>DB: Top 20
  A-->>UI: task://event 进度
  UI->>A: export_markdown
```

## 4. 前端

### 4.1 页面结构

- `src/App.vue`：三栏工作台 + 顶栏 + 状态栏 + 设置弹窗。
- `src/components/QueryPanel.vue`：自然语言输入、开始/取消、扩展连接提示、历史任务。
- `src/components/RunPanel.vue`：任务进度、步骤时间线、登录/风控时的继续操作。
- `src/components/ResultPanel.vue`：Top 20 商品、AI 理由、打开商品、导出 Markdown。
- `src/components/SettingsPanel.vue`：模型服务商、Base URL、模型名、API Key、Temperature、测试连接。

### 4.2 状态与事件

`src/stores/task.ts` 是前端任务状态的单一来源：

- 通过 Tauri `invoke` 调用 `create_task`、`get_task`、`resume_task` 等命令。
- 监听 `task://event` 更新步骤、商品、进度和运行状态。
- 监听 `browser://status` 更新扩展连接状态。
- 负责文本框原文的本地兜底解析：关键词、价格上限、评分下限、排序方式。

### 4.3 查询解析

任务创建时，前端把文本框原文和本地解析结果一起写入 `SearchSpec`。Agent 启动后优先调用已配置的模型，把原文解析为关键词、价格区间、评分下限、排序方式和排除词（`src-tauri/src/llm.rs` 的 `parse_search_spec`），成功后更新任务的 `spec_json`，并在“解析搜索需求”步骤显示解析结果。

未配置模型，或模型调用、JSON 解析失败时，使用前端规则兜底。兜底规则位于 `src/stores/task.ts`：

| 函数 | 作用 |
| --- | --- |
| `extractKeywords` | 去掉“我想要”“帮我搜索”“按照价格从低到高排序”“20元以内”等口语和条件，保留商品词 |
| `parsePriceMax` | 解析 `20元以内`、`不超过20`、`预算20`、`价格≤20` |
| `parseMinRating` | 解析 `评分4.8以上`、`4.8分以上` |
| `detectSort` | 解析 `按销量`、`最便宜`、`按评分` 等排序意图 |

筛选条件只来自查询文本，没有额外的点选筛选行。

### 4.4 搜索标签页

`background_search` 存在 `settings` 表，默认 `true`：

- 后台模式：扩展用 `chrome.tabs.create({ active: false })` 创建专用标签页，后续打开搜索页、采集、翻页都作用于这个标签页；检测到登录页、验证码或风控时，`focus` 把它切到前台；任务结束或取消后，Agent 发送 `close` 关闭专用标签页。
- 前台模式：复用当前淘宝标签页，与旧行为一致。
- 「打开淘宝」按钮始终前台打开，不受该设置影响。

## 5. Rust Agent

入口在 `src-tauri/src/lib.rs`：

1. 创建 AppData 目录、`profiles/`、`tasks/`。
2. 初始化 SQLite（`searchshop.db`）和迁移。
3. 启动 `ExtensionBridge` WebSocket 服务。
4. 启动 Agent 队列和 Tauri 命令注册。

`src-tauri/src/commands.rs` 负责命令层：

- `create_task` 校验关键词，限制 `max_pages` 到 1–10、`top_n` 到 1–50，写入任务并发送 `AgentCommand::Start`。
- `cancel_task`、`resume_task` 通过取消/恢复集合控制任务。
- `export_markdown` 读取任务和商品，生成 Markdown。
- 模型设置命令读写 SQLite 和系统凭据管理器。

`src-tauri/src/agent.rs` 负责一次任务：

1. 检查扩展连接。
2. 写入 `running` 状态，执行解析、连接、登录检查步骤。
3. 打开搜索页；如果登录页或风控，进入 `waiting_human`，等待用户继续。
4. 最多 5 页：检查状态、提取商品、写步骤、去重、翻页。
5. 过滤、取候选、AI 重排或本地排序。
6. 写入 Top 20、完成状态，发出 `task://event`。

关键约束：

- 同一时间只有一个任务在跑（单 Agent 队列）。
- 每页提取结果为空会重试一次。
- 采集为空时任务失败，并提示检查登录、页面结构或风控。

## 6. 浏览器桥

实现：`src-tauri/src/bridge.rs`。

- 监听：`127.0.0.1:17890`，只绑定本机回环地址。
- 握手时校验 `Origin`：只接受本机扩展来源（`chrome-extension://`、`extension://`）或空 Origin；普通网页的 WebSocket 会被拒绝。
- 握手：扩展发送：

  ```json
  {
    "type": "hello",
    "token": "searchshop-local",
    "version": "0.1.0",
    "browser": "Edge"
  }
  ```

- 后端校验 `token`，记录浏览器类型和版本，向 UI 发送 `browser://status`。
- 命令格式：

  ```json
  { "id": "1", "action": "extract", "payload": {} }
  ```

- 扩展响应：

  ```json
  { "id": "1", "ok": true, "data": [] }
  ```

  或：

  ```json
  { "id": "1", "ok": false, "error": "没有打开的淘宝页面" }
  ```

支持的动作（`extension/background.js`）：

| action | 说明 |
| --- | --- |
| `open` | 打开/复用淘宝标签页并跳转 URL |
| `state` | 返回 URL、标题、登录页、登录文本、风控标记 |
| `extract` | 滚动并提取当前页商品 |
| `next` | 点击“下一页”或使用 `page` 参数 |
| `focus` | 激活淘宝标签页和窗口 |
| `ping` | 健康检查 |

桥按调用设置超时：打开页面 40s、提取 20s、翻页 40s。连接断开时，所有未完成请求都会收到失败结果。

> `searchshop-local` 只是本机握手标记，不是强认证。不要将 `17890` 暴露到局域网或公网。

## 7. 浏览器扩展

`extension/background.js` 是 MV3 service worker，权限：

- `scripting`：向当前淘宝页注入只读的提取函数。
- host permissions：`*://*.taobao.com/*`、`*://*.tmall.com/*`。
- 不申请 `tabs` 权限；标签页查询/更新只针对 host 权限覆盖的淘宝/天猫页面。

### 7.1 登录与风控检测

`readPageState` 读取页面文本和 URL，判断：

- 登录页（`login.taobao.com` / `login.tmall.com`）。
- 登录文本（“亲，请登录”“扫码登录”等）。
- 已登录标志（“我的淘宝”“购物车”等）。
- 风控标记（验证码、滑块、安全验证、`punish`、`captcha`、`x5sec` 等）。

后端在登录检查失败或风控时暂停任务，等待用户处理。

### 7.2 商品提取

`readProducts` 在页面内执行：

1. 回到顶部。
2. 按半屏步进向下滚动。
3. **每滚一屏就收集一次**商品锚点，累加到 `seen`/`items`，避免懒加载或虚拟列表把上方行卸载后漏掉。
4. 底部再等待并补采一次。
5. 返回去重后的商品数组。

选择器匹配：

```text
a[href*="item.taobao.com/item.htm"]
a[href*="detail.tmall.com/item.htm"]
a[href*="item.tmall.com/item.htm"]
```

每张卡片解析标题、价格、销量、评分、店铺、图片、商品 URL，并判断是否包含“广告/掌柜热卖/热卖推荐”。

淘宝搜索页 7×7 的 49 个格子中可能包含若干搜索广告（`click.simba.taobao.com` 等）。如果广告位占用了格子，这些链接不匹配商品选择器，自然商品会少于 49 个。任务步骤会同时显示“原始 N 条，解析 M 条”，用于区分页面实际可提取数量和解析后的数量。

## 8. 筛选与排序

### 8.1 候选过滤

`src-tauri/src/ranking.rs` 先做过滤：

- 排除 `sponsored = true`。
- 应用 `price_min`、`price_max`、`min_rating`（评分未知时不因下限被排除）。
- 应用 `exclude` 关键词。
- 按 `sort` 排序：
  - `price_asc`：价格升序。
  - `sales_desc`：销量降序。
  - `rating_desc`：评分降序。
  - 其他：本地综合分降序。

然后优先保留标题命中搜索关键词的商品（型号按整体匹配，例如 `ESP32-C5` 不会命中 `ESP32-P4`），再截取最多 60 个候选交给重排。

### 8.2 本地综合分

未配置模型或模型失败时使用：

```text
score = 销量分 × 0.55 + 评分分 × 0.25 + 价格分 × 0.20
```

- 销量分：`ln(1 + sales) / ln(1 + 100000)`，截断到 0–1。
- 评分分：`(rating - 4.0) / 1.0`，截断到 0–1；未知评分给 0.55。
- 价格分：有价格上限时，越接近上限越低；没有上限时给 0.7。

### 8.3 AI 重排

`src-tauri/src/llm.rs`：

- 每批最多 20 个候选，最多 60 个候选。
- Prompt 包含：用户原始需求、搜索关键词、排序意图、价格/评分过滤、候选商品的 id/title/price/sales/rating/shop。
- 相关性是硬门槛：型号或品类不匹配的商品必须 `keep=false`，即使价格更低也不能入选（例如搜索 `ESP32-C5` 时，`ESP32-P4`、`ESP32-C3`、`ESP32-S3` 都不相关）。
- 要求模型只输出：

  ```json
  {
    "items": [
      { "id": "商品ID", "keep": true, "score": 88, "reason": "不超过 30 字的中文理由" }
    ]
  }
  ```

- 解析时兼容 ```json 代码块和裸 JSON；校验 id 必须属于当前批次；分数截断到 0–100；`keep` 缺省为 `true`。
- `keep=false` 的商品直接剔除，只对保留商品按模型分数排序并截取 Top N。
- 模型未返回评分的候选，用本地分补齐。
- 任何一批失败都会整体回退本地排序，并在任务步骤里显示原因；如果模型把所有候选都判定为不相关，任务会提示没有匹配关键词的商品。

### 8.4 价格标注与核价

- 淘宝搜索卡片展示的是最低 SKU 价，可能是天线、外壳等配件，不代表主商品价格；界面保留小数，并提示可用「核价」确认。
- 重排提示词要求模型对显著低于同批中位价的商品标注“可能为最低 SKU/配件价”；本地还会把这类商品的重排分数上限压到 30，避免价格升序时排在前面。
- 结果卡片的「核价」调用 `check_product_price`：扩展在后台标签页打开商品详情，逐个点击套餐选项读取价格，并解析快递/运费信息；后端用关键词 token（型号、开发板等）筛选主 SKU，取匹配项中价格最低者，将“商品价 + 运费”作为最终价格更新到商品，并在 AI 理由中注明运费和合计。

## 9. 模型配置

非敏感设置存在 SQLite `settings` 表：

| key | 说明 |
| --- | --- |
| `llm_provider` | `deepseek` / `openai` / `ollama` / `custom` |
| `llm_base_url` | 例如 `https://api.deepseek.com/v1` |
| `llm_model` | 模型名 |
| `llm_temperature` | 0–2，默认 0.2 |

API Key 使用 `keyring` 保存到系统凭据管理器（服务名 `SearchShop`），不写入 SQLite，也不返回给前端。前端只能读到 `apiKeySet` 布尔值。

`configured` 标记配置是否真正保存过；没有保存过配置时，Agent 不会调用模型，直接走本地排序。远程端点必须使用 HTTPS；只有 `127.0.0.1`、`localhost`、`::1` 允许 HTTP。

请求地址：

- Base URL 以 `/chat/completions` 结尾时直接使用。
- 否则追加 `/chat/completions`。
- 例如 `http://127.0.0.1:11434/v1` → `http://127.0.0.1:11434/v1/chat/completions`。

测试连接使用一条很短的“只回复 OK”请求；超时 60 秒。

## 10. 数据库

迁移：`src-tauri/migrations/0001_init.sql`。

核心表：

| 表 | 用途 |
| --- | --- |
| `tasks` | 任务主表：query、spec_json、status、progress、total、error、时间戳 |
| `task_steps` | 任务步骤：seq、kind、status、message、screenshot_path |
| `products` | 商品：site_item_id、title、price、sales、rating、shop、url、sponsored、ai_score、ai_reason、rank_no |
| `settings` | 非敏感设置键值对 |

迁移里还包含 `site_sessions` 和 `llm_cache` 两张预留表，当前版本未使用。

数据目录：

```text
%APPDATA%\com.searchshop.app\
├─ searchshop.db
├─ profiles\
└─ tasks\
```

SQLite 使用 WAL；任务、步骤和商品会实时写入，UI 通过 Tauri 事件增量更新。

## 11. 人工接管与失败处理

| 场景 | 行为 |
| --- | --- |
| 扩展未连接 | 任务直接失败，提示加载扩展 |
| 登录页 / 登录文本 | 进入 `waiting_human`，等待用户登录后继续 |
| 验证码 / 滑块 / 风控 | 进入 `waiting_human`，等待用户处理后继续 |
| 提取为空 | 等待 1.8s 重试一次；仍为空则任务失败 |
| 翻页失败 | 尝试 URL `page` 参数；仍失败则结束采集 |
| 模型未配置 | 使用本地综合分排序 |
| 模型请求失败 / JSON 非法 | 回退本地排序，步骤中显示原因 |
| 任务取消 | 设置 `cancelled`，停止后续步骤 |

## 12. 安全模型

- 浏览器 Cookie 和登录态始终留在用户的浏览器里。
- 扩展只访问淘宝/天猫标签页，只和本机 WebSocket 通信。
- API Key 在系统凭据管理器；SQLite 中没有密钥。
- 没有云端后端和遥测。
- 商品标题、价格、销量、评分、店铺名会发送到用户配置的 LLM 端点；敏感场景建议用本地模型。
- 本地桥 token 不是强认证；不要把 `17890` 暴露出去。
- 项目不绕过验证码/风控，登录和验证由用户完成。

更多安全说明见 [SECURITY.md](../SECURITY.md)。

## 13. 扩展点

- 新增站点：扩展 host permissions、`taobao.rs` 的 URL/解析、`SearchSpec.site`。
- 新增排序策略：`ranking.rs` 的 `filtered_sorted` 和 `llm.rs` 的 prompt。
- 新增查询语法：`src/stores/task.ts` 的解析函数。
- 新增模型协议：`llm.rs` 的请求/响应适配层。
- 新增结果字段：`ProductSeed`/`Product`、数据库迁移、结果面板。

欢迎通过 Issue 讨论较大改动，再提交 PR。
