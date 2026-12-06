# SearchShop

> 用你自己的淘宝登录态，让 AI 帮你搜索、筛选和排序商品。

[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11-blue)
![Tauri](https://img.shields.io/badge/Tauri-2-24C8DB?logo=tauri&logoColor=white)
![Vue](https://img.shields.io/badge/Vue-3-42B883?logo=vue.js&logoColor=white)
![Rust](https://img.shields.io/badge/Rust-stable-000000?logo=rust&logoColor=white)

<details>
<summary><strong>English overview</strong></summary>

SearchShop is a desktop AI shopping-search workbench for Taobao. It reuses your own logged-in Edge/Chrome session through a small extension, collects up to five search-result pages, filters and ranks the products with a local or OpenAI-compatible LLM, and exports a Markdown report.

- **Browser-session collection**: no cookie export, no headless login.
- **Natural-language query**: keywords, price cap, rating floor and sort mode are parsed from the text.
- **LLM reranking**: any OpenAI-compatible `/chat/completions` endpoint, including local models.
- **Local-first**: browser data stays in the browser; the API key is stored in the OS credential manager; SQLite stays on your machine.
- **Stack**: Tauri 2, Vue 3, TypeScript, Rust, SQLite.

[快速开始](#快速开始) · [Architecture](docs/ARCHITECTURE.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [MIT License](LICENSE)

*SearchShop is not affiliated with Taobao or Alibaba. Use it for personal, lawful shopping research and respect the site's terms of service.*

</details>

## 目录

- [为什么做这个](#为什么做这个)
- [功能](#功能)
- [架构](#架构)
- [快速开始](#快速开始)
- [使用](#使用)
- [查询语法](#查询语法)
- [模型配置](#模型配置)
- [项目结构](#项目结构)
- [隐私与安全](#隐私与安全)
- [已知限制](#已知限制)
- [路线图](#路线图)
- [贡献](#贡献)
- [许可证](#许可证)

## 为什么做这个

淘宝等购物网站在搜索前通常要求登录。用无头浏览器或导出 Cookie 的方案，既容易触发验证码/风控，也把账号凭据暴露给了第三方。

SearchShop 换了一个思路：

1. 用浏览器扩展复用你**已经登录的日常浏览器**，不导出 Cookie，不模拟登录。
2. 由桌面端编排搜索、翻页、提取和排序。
3. 登录、扫码、滑块或验证码交给用户本人处理；处理完后任务继续。
4. 商品筛选和排序可以交给本地模型或任意 OpenAI 兼容模型。

这个项目适合个人做购物调研、对比和记录，不面向大规模采集。

## 功能

- **自然语言搜索**：`20元以内ESP32-C5`、`500元以内机械键盘，评分4.8以上，按销量`；优先由已配置模型解析关键词与筛选条件，未配置模型时使用本地规则兜底。
- **使用真实浏览器会话**：通过 Edge/Chrome 扩展操作你已登录的淘宝页面。
- **后台搜索**：默认在独立后台标签页执行搜索采集，只有登录/验证码时才自动切到前台；可在设置页关闭，改为使用当前标签页。
- **人工接管**：检测到登录页、验证码或风控时暂停，用户处理后可继续任务。
- **多页采集**：默认 5 页，支持懒加载滚动、逐屏累积、去重和广告过滤。
- **AI 重排**：默认取 60 个候选，先由模型剔除型号/品类不匹配的商品，再按相关性、性价比、销量和风险排序，输出 Top 20；明显低于同批中位价的商品会标注“可能是配件/最低 SKU 价”并降权。
- **结果核价**：每条结果可点「核价」，扩展在后台打开商品详情页解析套餐，自动选择与关键词匹配的主 SKU（如“开发板”套餐）；识别到运费时会把运费计入最终价格并注明。
- **本地回退**：未配置模型或模型调用失败时，自动使用本地综合分排序，并在时间线里说明原因。
- **模型设置**：DeepSeek、OpenAI、Ollama 或任意 OpenAI 兼容端点；API Key 存在系统凭据管理器。
- **任务与导出**：SQLite 保存任务、步骤、商品和设置；结果可导出 Markdown。
- **桌面体验**：Tauri 2 原生窗口，三栏工作台，任务时间线和历史记录。

## 架构

```mermaid
flowchart LR
  UI["Vue 3 UI"] -->|Tauri IPC| Rust["Rust Agent"]
  Rust --> DB[("SQLite")]
  Rust <-->|"WebSocket 127.0.0.1:17890"| EXT["Edge/Chrome Extension"]
  EXT <-->|"DOM / Tabs"| TB["Taobao"]
  Rust -->|"OpenAI-compatible /chat/completions"| LLM["Local / Remote LLM"]
```

- **Vue 3 + TypeScript**：三栏工作台、任务时间线、设置页、结果导出。
- **Rust Agent**：任务队列、浏览器桥接、采集编排、筛选、排序、Markdown 导出。
- **浏览器扩展**：在你自己的浏览器里打开淘宝、读取页面状态、滚动并提取商品。
- **SQLite**：任务、步骤、商品、设置等本地数据。
- **LLM**：通过 OpenAI 兼容接口做候选商品重排；未配置时回退本地排序。

更详细的模块、数据流、桥协议和数据库表说明见 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)。

## 快速开始

### 环境要求

当前主要在 **Windows 10/11** 上开发和验证。

- Node.js 20+ 与 npm
- Rust stable（MSVC toolchain）
- Visual Studio Build Tools，勾选 **使用 C++ 的桌面开发**（含 Windows SDK）
- WebView2（Windows 11 通常自带）
- Edge 或 Chrome

macOS / Linux 理论上有机会运行，但尚未验证，欢迎提交适配 PR。

### 克隆与开发

```bash
git clone https://github.com/VampireMao/SearchShop.git
cd SearchShop
npm install
npm run tauri dev
```

### 构建安装包

```bash
npm run tauri build
```

构建产物：

```text
src-tauri/target/release/search-shop.exe
src-tauri/target/release/bundle/nsis/SearchShop_<version>_x64-setup.exe
src-tauri/target/release/bundle/msi/SearchShop_<version>_x64_en-US.msi
```

首次构建 NSIS/MSI 时，Tauri 可能会下载 WiX / NSIS 工具链。

### GitHub Actions 自动发布

仓库内置两个 workflow：

- `.github/workflows/ci.yml`：push 到 `main` 或提交 PR 时，安装依赖、构建前端并运行 Rust 单测。
- `.github/workflows/release.yml`：推送 `v*` tag 时，校验 tag 与 `tauri.conf.json` 版本一致，构建 NSIS/MSI，并自动发布到 GitHub Releases。

发布新版本：

```bash
# 先同步 package.json、src-tauri/tauri.conf.json、src-tauri/Cargo.toml 的版本号
git tag v0.3.0
git push origin main
git push origin v0.3.0
```

tag 版本必须和 `tauri.conf.json` 的 `version` 一致，否则 Release workflow 会失败。详细流程见 [CONTRIBUTING.md](CONTRIBUTING.md#发布流程)。

### 加载浏览器扩展

扩展是未打包的 Manifest V3 扩展，需要手动加载：

1. 启动 SearchShop。
2. 打开 `edge://extensions`（Chrome 为 `chrome://extensions`）。
3. 打开 **开发者模式**。
4. 点击 **加载解压缩的扩展**，选择项目里的 `extension/` 目录。
5. 确认扩展徽标显示 `ON`，并且 App 里显示“扩展已连接”。

如果使用安装包，点击 App 里的 **打开扩展目录**，加载安装目录下的 `extension` 文件夹即可。

> 扩展只申请 `scripting` 权限和淘宝/天猫域名的 host 权限；它只和本机 `ws://127.0.0.1:17890` 通信，不上传任何数据。

详细说明见 [extension/README.md](extension/README.md)。

## 使用

1. 在左侧输入自然语言需求，例如：

   ```text
   20元以内ESP32-C5
   500元以内机械键盘，评分4.8以上，按销量
   帮我搜索最便宜的ESP32S3模组
   ```

2. 点 **开始搜索**。
3. 如果弹出登录页、验证码或滑块，在浏览器里手动处理；处理完后点 **继续**。
4. 在中间时间线查看采集和排序进度。
5. 在右侧查看 Top 20 结果，点 **打开** 跳转商品，或点 **导出 Markdown** 保存报告。

筛选条件现在**只从查询文本中解析**，没有额外的点选筛选行。价格、评分、排序都建议直接写在句子里。

## 查询语法

| 输入表达 | 解析结果 |
| --- | --- |
| `500元以内`、`不超过500`、`预算500`、`价格≤500` | 价格上限 `priceMax` |
| `评分4.8以上`、`4.8分以上` | 评分下限 `minRating` |
| `按销量`、`销量优先`、`热销` | `sales_desc` |
| `最便宜`、`低价`、`按价格`、`价格从低到高` | `price_asc` |
| `按评分`、`评分从高`、`好评优先` | `rating_desc` |
| 其他描述 | 商品关键词 `keywords` |

例如 `20元以内ESP32-C5` 会被解析为：

```json
{
  "keywords": "ESP32-C5",
  "priceMax": 20.0,
  "minRating": null,
  "sort": "relevance"
}
```

默认采集 5 页，每页会滚动加载并逐屏累积商品；广告位（`click.simba.taobao.com` 等）会被排除。因此页面 49 个格子不一定都是自然商品，任务步骤会同时显示“原始 N 条，解析 M 条”。

## 模型配置

点击右上角 **设置**：

| 服务商 | Base URL 示例 | 模型示例 |
| --- | --- | --- |
| DeepSeek | `https://api.deepseek.com/v1` | `deepseek-chat` |
| OpenAI | `https://api.openai.com/v1` | `gpt-4o-mini` |
| Ollama | `http://127.0.0.1:11434/v1` | `qwen2.5:7b` |
| 自定义 | 任意 OpenAI 兼容地址 | 你的模型名 |

- 接口需要兼容 OpenAI 的 `POST /chat/completions`。
- Base URL 可以填到 `/v1`，也可以直接填完整的 `/chat/completions`。
- 远程端点必须使用 `https://`；只有 `127.0.0.1`、`localhost` 等本机地址允许 `http://`。
- API Key 保存到系统凭据管理器（Windows Credential Manager），不会写入 SQLite，也不会回传给前端；前端只知道“是否已保存”。
- 未保存模型配置时不会调用任何模型端点，直接使用本地排序。
- 建议先点 **测试连接**，成功后再保存。
- 模型需要能按提示返回 JSON；如果返回格式不合法，任务会自动回退到本地排序，并在时间线里显示原因。

## 项目结构

```text
SearchShop/
├─ .github/workflows/      # CI 与 Release
├─ src/                    # Vue 3 前端
│  ├─ components/          # 三栏工作台、设置页等
│  ├─ stores/task.ts       # 任务状态、查询解析、事件处理
│  ├─ api.ts               # Tauri 命令封装与类型
│  └─ styles.css           # 主题与布局
├─ src-tauri/              # Rust 后端
│  ├─ src/
│  │  ├─ agent.rs          # 任务编排、采集、排序、人工接管
│  │  ├─ bridge.rs         # 本地 WebSocket 扩展桥
│  │  ├─ commands.rs       # Tauri 命令
│  │  ├─ db.rs             # SQLite 访问与迁移
│  │  ├─ llm.rs            # OpenAI 兼容模型调用与重排
│  │  ├─ ranking.rs        # 本地筛选与综合分
│  │  ├─ taobao.rs         # 淘宝 URL、页面解析
│  │  └─ markdown.rs       # 结果导出
│  ├─ migrations/          # SQLite 迁移
│  └─ tauri.conf.json
├─ extension/              # Edge/Chrome Manifest V3 扩展
├─ docs/ARCHITECTURE.md    # 架构与协议细节
├─ CONTRIBUTING.md
├─ SECURITY.md
└─ LICENSE
```

## 隐私与安全

- **没有云端后端**：SearchShop 不提供账号系统，也没有遥测。
- **Cookie 不离开浏览器**：扩展直接在你的浏览器标签页里操作淘宝，不导出 Cookie 或登录态。
- **API Key 不进数据库**：保存在系统凭据管理器；SQLite 只存 Base URL、模型名等非敏感设置。
- **本地桥接**：Rust 只监听 `127.0.0.1:17890`，扩展通过本机 WebSocket 连接。
- **LLM 数据**：候选商品的标题、价格、销量、评分和店铺名会发送到你配置的模型端点。介意隐私时请使用本地模型。
- **本地桥 token 不是强认证**：它只是扩展握手标记，本机其他进程理论上也能连接。不要把 `17890` 暴露到局域网或公网。

更多细节和漏洞报告方式见 [SECURITY.md](SECURITY.md)。

## 已知限制

- 淘宝页面结构和风控策略会变化，提取选择器可能失效。
- 登录、验证码和滑块必须人工处理；项目不绕过验证。
- 广告位会被排除，因此“49 个格子”不等于 49 个自然商品。
- 当前只验证了 Windows 10/11 + Edge/Chrome。
- 单机单任务队列，暂不支持并发采集或多账号。
- 模型输出 JSON 的稳定性取决于模型；失败时回退本地排序。
- 本项目与淘宝/阿里巴巴没有关联，请遵守网站服务条款和当地法律，不要用于大规模采集或商业爬取。

## 路线图

- [ ] 用 LLM 做查询规划（关键词、排除词、价格/评分条件）
- [ ] 支持更多购物站点
- [ ] macOS / Linux 适配与验证
- [ ] 更完整的单元测试和端到端测试
- [ ] 可配置页数、Top N、模型批量大小
- [ ] 提取规则插件化，降低页面改版影响
- [ ] 更友好的登录/风控提示和任务恢复

## 贡献

欢迎 Issue 和 PR。开发环境、提交规范、测试命令和 PR 检查清单见 [CONTRIBUTING.md](CONTRIBUTING.md)。

提交前请确认：

```bash
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
```

不要在 Issue、日志或截图中暴露 API Key、Cookie、订单信息或完整账号信息。

## 许可证

[MIT](LICENSE) © 2026 VampireMao

SearchShop 与淘宝、天猫、阿里巴巴集团没有关联。项目按“现状”提供，不提供任何形式的担保；使用产生的账号、数据或合规风险由使用者自行承担。
