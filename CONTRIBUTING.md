# 贡献指南

感谢你愿意改进 SearchShop。本文说明开发环境、代码约定、测试方式和 PR 流程。

## 开发环境

- Windows 10/11（当前主要验证平台）
- Node.js 20+ 与 npm
- Rust stable（MSVC toolchain）
- Visual Studio Build Tools，勾选 **使用 C++ 的桌面开发**
- WebView2
- Edge 或 Chrome

```bash
git clone https://github.com/VampireMao/SearchShop.git
cd SearchShop
npm install
npm run tauri dev
```

首次运行需要加载浏览器扩展：

1. 打开 `edge://extensions`（Chrome 为 `chrome://extensions`）。
2. 开启开发者模式。
3. 加载解压缩的扩展，选择 `extension/`。
4. 确认扩展徽标为 `ON`，App 显示“扩展已连接”。

## 提交前检查

```bash
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
```

建议同时运行：

```bash
cargo fmt --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets
```

如果改动了 `extension/background.js`，请在 `edge://extensions` 里点一次 **重新加载**，再手动跑一遍搜索流程。扩展不会热更新。

## 分支与提交

- 从 `main` 拉出分支：
  - `feat/短描述`
  - `fix/短描述`
  - `docs/短描述`
- 提交信息使用 Conventional Commits：
  - `feat: add llm query planner`
  - `fix: respect price cap parsed from query`
  - `docs: add architecture notes`
  - `refactor: split ranking pipeline`
- 一个 PR 尽量只做一件事；UI 改动附截图或录屏。

## PR 检查清单

- [ ] `npm run build` 通过
- [ ] `cargo test --manifest-path src-tauri/Cargo.toml` 通过
- [ ] GitHub Actions 的 `CI` workflow 通过
- [ ] 手动验证：扩展连接 → 搜索 → 翻页 → 排序 → 导出
- [ ] 没有提交 API Key、Cookie、订单信息、数据库或构建产物
- [ ] UI 文案为中文，代码注释简洁
- [ ] 行为变化同步更新 README / docs/ARCHITECTURE.md

## 代码约定

### 前端

- Vue 3 `<script setup lang="ts">`。
- 类型定义放在 `src/api.ts`，任务状态集中在 `src/stores/task.ts`。
- 样式使用 `src/styles.css` 里的 CSS 变量和现有组件类，避免引入新的 UI 框架。
- 查询解析只依赖文本，不再增加单独的点选筛选控件。

### Rust

- 命令层在 `src-tauri/src/commands.rs`，业务编排在 `agent.rs`。
- 数据库访问集中在 `db.rs`；新增字段需要同步迁移。
- 网络/浏览器调用使用 `anyhow::Result` 向上传递，命令层转成 `String` 给前端。
- 修改淘宝页面解析时，优先保留“原始/解析”计数，方便排查。

### 扩展

- MV3 service worker，保持无构建、可直接加载。
- 注入到页面的函数必须自包含，不能引用扩展作用域变量。
- 新增 host permission 需要在 PR 中说明原因。
- 不要在扩展里读取或上传 Cookie。

## 数据与密钥

- 本地数据库：`%APPDATA%\com.searchshop.app\searchshop.db`。
- API Key：系统凭据管理器，不在仓库和 SQLite 中。
- `.gitignore` 已排除 `src-tauri/target`、数据库、`.env`、本地测试产物和 Trae 临时目录。
- 提交前可以运行：

  ```bash
  git status --short
  ```

  确认没有意外加入的大文件或敏感文件。

## 测试模型

- 推荐用本地 Ollama、LM Studio、vLLM 等 OpenAI 兼容端点做联调。
- 如果使用远程模型，请使用自己的 Key，并只放在设置页里。
- 不要在 Issue、PR、日志或截图中暴露 Key、Cookie、订单信息或完整账号信息。
- 模型返回非法 JSON 时应回退本地排序；新增模型适配时请保留这个回退行为。

## 发布流程

发布由 GitHub Actions 完成，维护者只需要推 tag。

1. 同步版本号：
   - `package.json`
   - `src-tauri/tauri.conf.json`
   - `src-tauri/Cargo.toml`
2. 同步 lockfile：

   ```bash
   npm install --package-lock-only --ignore-scripts
   ```

3. 提交版本变更。
4. 打 tag 并推送：

   ```bash
   git tag v0.1.3
   git push origin main
   git push origin v0.1.3
   ```

5. GitHub Actions 的 `Release` workflow 会：
   - 校验 tag 与 `tauri.conf.json` 版本一致。
   - 构建 NSIS/MSI。
   - 创建/更新 GitHub Release 并上传安装包。

`releaseDraft` 当前为 `false`，会直接发布；如果希望先审核，把 `.github/workflows/release.yml` 里的 `releaseDraft` 改为 `true`。

## 报告问题

请提供：

- SearchShop 版本、Windows 版本、Edge/Chrome 版本。
- 复现步骤和预期结果。
- 相关任务时间线文字或截图（先脱敏）。
- 如果是页面提取问题，说明是第几页、原始条数、解析条数，以及页面是否改版。

安全问题请不要开公开 Issue，按 [SECURITY.md](SECURITY.md) 的流程私密报告。

## 文档

- 用户文档：`README.md`
- 架构与协议：`docs/ARCHITECTURE.md`
- 扩展说明：`extension/README.md`
- 安全说明：`SECURITY.md`

行为、配置、协议或数据模型变化时，请同步更新对应文档。
