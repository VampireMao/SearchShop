# SearchShop Bridge

SearchShop 的浏览器扩展。它在你已经登录的 Edge/Chrome 里执行搜索、滚动和商品提取，不导出 Cookie，也不模拟登录。

## 安装

扩展是未打包的 Manifest V3 扩展，需要手动加载。

### 从源码运行

1. 启动 SearchShop（`npm run tauri dev` 或运行安装后的 App）。
2. 打开 `edge://extensions`（Chrome 为 `chrome://extensions`）。
3. 开启 **开发者模式**。
4. 点击 **加载解压缩的扩展**，选择本目录 `extension/`。
5. 确认扩展徽标显示 `ON`，App 顶栏显示“扩展已连接”。

### 从安装包运行

点击 App 里的 **打开扩展目录**，加载安装目录下的 `extension` 文件夹。安装包会把扩展放在资源目录的 `_up_\extension` 下。

> 如果同时保留了开发目录和安装目录两个副本，请只启用一个，避免两个实例同时连接本地桥。

## 权限

```json
{
  "permissions": ["scripting"],
  "host_permissions": ["*://*.taobao.com/*", "*://*.tmall.com/*"]
}
```

- `scripting`：向当前淘宝页面注入只读的商品提取函数。
- host permissions：只允许操作淘宝和天猫页面。
- 不申请 `tabs` 权限，不会读取所有标签页的 URL/标题。

扩展不读取 Cookie，不访问其他网站，不上传页面内容。

## 工作方式

扩展通过本机 WebSocket 连接 SearchShop：

```text
ws://127.0.0.1:17890
```

握手：

```json
{
  "type": "hello",
  "token": "searchshop-local",
  "version": "0.1.3",
  "browser": "Edge"
}
```

App 只接受扩展来源的 WebSocket 握手（`chrome-extension://`、`extension://` 或空 Origin），普通网页无法直接连接本地桥。

之后 App 发送命令，扩展执行并返回结果：

```json
{ "id": "1", "action": "extract", "payload": {} }
```

```json
{ "id": "1", "ok": true, "data": [] }
```

动作：

| action | 作用 |
| --- | --- |
| `open` | 打开或复用淘宝标签页；`payload.background=true` 时使用后台专用标签页 |
| `close` | 关闭后台搜索专用标签页 |
| `state` | 检测登录页、登录文本、风控和页面标题 |
| `extract` | 滚动并提取当前页商品 |
| `next` | 点击“下一页”或使用 URL `page` 参数 |
| `inspect` | 在后台标签页打开商品详情，逐个点击套餐并读取价格 |
| `focus` | 激活淘宝标签页 |
| `ping` | 健康检查 |

## 商品提取

淘宝搜索页的商品是懒加载的，下面几行需要滚动才进入 DOM。`readProducts` 会：

1. 回到顶部。
2. 按半屏步进向下滚动。
3. 每滚一屏收集一次商品，累加去重，避免虚拟列表卸载上方行后漏掉。
4. 到底部再等待并补采一次。
5. 返回标题、价格、销量、评分、店铺、图片和商品 URL。

页面 7×7 的 49 个格子里可能包含若干搜索广告（`click.simba.taobao.com` 等），这些广告不会被当作自然商品。因此“原始条数”可能少于 49，而“解析条数”是实际自然商品数。

## 登录与风控

扩展只负责检测，不绕过验证：

- 登录页 / “亲，请登录” / “扫码登录” → App 进入等待人工状态。
- 验证码 / 滑块 / 安全验证 / `punish` / `captcha` / `x5sec` → App 进入等待人工状态。

在浏览器里完成登录或验证后，回到 App 点击 **继续**。

## 故障排查

| 现象 | 处理 |
| --- | --- |
| 徽标显示 `OFF` | 确认 App 正在运行；关闭多余的 App 实例；点扩展图标或重新加载扩展 |
| App 显示“扩展未连接” | 在扩展管理页重新加载 SearchShop Bridge |
| 搜索页没有打开 | 确认已登录淘宝；检查扩展是否有淘宝/天猫 host 权限 |
| 一直卡在验证码 | 在浏览器里手动完成验证，再回 App 点继续 |
| 提取条数明显变少 | 淘宝页面可能改版；查看 App 的“原始/解析”条数并提交 Issue |
| 端口冲突 | 关闭其他 SearchShop 实例，确保只有一个进程占用 `17890` |

## 开发

- 直接修改 `background.js` 或 `manifest.json`。
- 在 `edge://extensions` 里点 **重新加载** 才会生效；扩展不会热更新。
- 注入到页面的函数必须自包含，不能引用扩展作用域变量。
- 不要读取或上传 Cookie。

## 安全

- 只连接本机 `127.0.0.1:17890`。
- 固定 token `searchshop-local` 只是本机握手标记，不是强认证。
- 不要把 `17890` 暴露到局域网或公网。
- 更多说明见 [SECURITY.md](../SECURITY.md)。
